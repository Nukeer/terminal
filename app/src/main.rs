// Release builds are a GUI program on Windows: no console window behind the terminal.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! `term`: one window running the user's shell (cycle 001 walking skeleton, FR1–FR8).
//!
//! Threads (plan §Architecture): the winit loop owns the window, GPU and input; a reader thread
//! feeds shell output to the emulator and wakes the loop; a writer thread owns the shell's
//! input (`shell_input`), so no other thread ever blocks on it; a watcher thread notices the
//! shell exiting. The emulator sits behind a mutex held only for `feed` and `snapshot`.
mod capture;
mod input;
mod screen;
mod shell_input;

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use term_config::{Config, Loaded};
use term_pty::{Pty, PtySize};
use term_render::{Gpu, PREFERRED_FORMATS, Renderer, SwashRasterizer};
use term_vt::{GridSnapshot, KeyAction, KeyEvent, Rgb, Terminal};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

use screen::{Point, Selection};

#[derive(Debug)]
enum UserEvent {
    /// The shell wrote output; a frame is due.
    Output,
    /// The shell exited with this code.
    Exited(i32),
}

use shell_input::ShellInput;

/// How long a non-zero exit code stays on screen before the window closes (`contracts/pty.md`).
const EXIT_NOTICE: Duration = Duration::from_secs(1);

/// Default foreground/background of each colour scheme (`contracts/config.md`).
fn scheme_colors(name: &str) -> (Rgb, Rgb) {
    let rgb = |v: u32| Rgb {
        r: (v >> 16) as u8,
        g: (v >> 8) as u8,
        b: v as u8,
    };
    match name {
        "default-light" => (rgb(0x1d1f21), rgb(0xffffff)),
        _ => (rgb(0xc5c8c6), rgb(0x1d1f21)),
    }
}

struct App {
    loaded: Loaded,
    opts: capture::Options,
    proxy: EventLoopProxy<UserEvent>,
    running: Option<Running>,
    exit_code: i32,
    /// Set when the shell exited with a non-zero code: close the window at this instant.
    close_at: Option<std::time::Instant>,
}

struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_cfg: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,

    term: Arc<Mutex<Terminal>>,
    /// Set by the reader when it queued a wake-up; cleared when a frame starts.
    pending: Arc<AtomicBool>,
    input: ShellInput,
    pty: Option<Arc<Mutex<Pty>>>,
    grid: GridSnapshot,
    shell_name: String,
    title: String,

    mods: ModifiersState,
    pointer: PhysicalPosition<f64>,
    selection: Option<Selection>,
    selecting: bool,
    /// Rows whose selection highlight must be repainted on the next frame.
    selection_rows: Vec<u16>,
    scroll_px: f64,
    notice: Option<String>,
    notice_cleared: bool,
    clipboard: Option<arboard::Clipboard>,
    /// Scripted run for documentation screenshots (`--capture`).
    script: Option<capture::Script>,
}

impl App {
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let config: &Config = &self.loaded.config;
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("term")
                        .with_inner_size(LogicalSize::new(900.0, 560.0)),
                )
                .map_err(|e| format!("cannot open a window: {e}"))?,
        );
        window.set_ime_allowed(true);

        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(event_loop.owned_display_handle()),
            ));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("cannot create a GPU surface: {e}"))?;
        let gpu =
            pollster::block_on(Gpu::new(instance, Some(&surface))).map_err(|e| e.to_string())?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        let mut surface_cfg = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the GPU cannot present to this window")?;
        if let Some(f) = PREFERRED_FORMATS.iter().find(|f| caps.formats.contains(f)) {
            surface_cfg.format = *f;
        }
        // Mailbox: never block on vsync, always show the newest frame (lowest latency).
        surface_cfg.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        surface_cfg.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &surface_cfg);

        let raster = SwashRasterizer::from_system(
            &config.font_family,
            config.font_size,
            window.scale_factor() as f32,
        )
        .map_err(|e| e.to_string())?;
        let mut warnings = self.loaded.warnings.clone();
        if let Some(f) = raster.missing_family() {
            warnings.push(format!(
                "font family \"{f}\" is not installed, using the system monospace font"
            ));
        }
        let renderer = Renderer::new(
            &gpu.device,
            &gpu.queue,
            surface_cfg.format,
            Box::new(raster),
        );
        let (cols, rows) = renderer.grid_size_for(size.width, size.height);

        let m = renderer.cell_metrics();
        let mut term =
            Terminal::new(cols, rows, config.scrollback_lines).map_err(|e| e.to_string())?;
        let _ = term.resize(cols, rows, (m.width, m.height));
        let (fg, bg) = scheme_colors(&config.color_scheme);
        let _ = term.set_default_colors(fg, bg);
        let term = Arc::new(Mutex::new(term));
        let pending = Arc::new(AtomicBool::new(false));

        let mut notice = (!warnings.is_empty()).then(|| screen::notice_text(&warnings));
        let shell = self
            .opts
            .command
            .clone()
            .unwrap_or_else(term_pty::default_shell);
        let shell_name = std::path::Path::new(&shell.program)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "term".into());
        window.set_title(&shell_name);

        let (input, pty) = match Pty::spawn(Some(&shell), PtySize { cols, rows }) {
            Ok(pty) => {
                let input = ShellInput::spawn(pty.writer().map_err(|e| e.to_string())?);
                let reader = pty.reader().map_err(|e| e.to_string())?;
                spawn_reader(
                    reader,
                    term.clone(),
                    input.clone(),
                    pending.clone(),
                    self.proxy.clone(),
                );
                let pty = Arc::new(Mutex::new(pty));
                spawn_watcher(pty.clone(), self.proxy.clone());
                (input, Some(pty))
            }
            Err(e) => {
                notice = Some(format!("shell `{}` failed to start: {e}", shell.program));
                (ShellInput::spawn(Box::new(std::io::sink())), None)
            }
        };

        Ok(Running {
            window,
            surface,
            surface_cfg,
            gpu,
            renderer,
            term,
            pending,
            input,
            pty,
            grid: GridSnapshot::default(),
            shell_name,
            title: String::new(),
            mods: ModifiersState::empty(),
            pointer: PhysicalPosition::new(0.0, 0.0),
            selection: None,
            selecting: false,
            selection_rows: Vec::new(),
            scroll_px: 0.0,
            notice,
            notice_cleared: false,
            clipboard: arboard::Clipboard::new().ok(),
            script: self.opts.capture.clone().map(|out| capture::Script {
                typed: self.opts.typed.clone(),
                out,
                last_output: std::time::Instant::now(),
                started: std::time::Instant::now(),
            }),
        })
    }
}

/// Shell output → emulator. Replies the emulator owes the shell (device attributes, cursor
/// reports) are queued back without blocking. One wake-up is queued per burst, however many
/// reads it takes.
fn spawn_reader(
    mut reader: Box<dyn Read + Send>,
    term: Arc<Mutex<Terminal>>,
    input: ShellInput,
    pending: Arc<AtomicBool>,
    proxy: EventLoopProxy<UserEvent>,
) {
    std::thread::Builder::new()
        .name("pty-reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let replies = {
                    let mut t = term.lock().expect("terminal lock");
                    t.feed(&buf[..n]);
                    t.take_replies()
                };
                if !replies.is_empty() {
                    input.reply(&replies);
                }
                if !pending.swap(true, Ordering::AcqRel)
                    && proxy.send_event(UserEvent::Output).is_err()
                {
                    break;
                }
            }
        })
        .expect("spawn reader thread");
}

/// ConPTY keeps the output pipe open after the child exits, so end-of-file alone cannot tell
/// us the shell is gone; poll its exit status instead (cheap: one syscall per 100 ms).
fn spawn_watcher(pty: Arc<Mutex<Pty>>, proxy: EventLoopProxy<UserEvent>) {
    std::thread::Builder::new()
        .name("pty-watcher".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let status = pty.lock().expect("pty lock").try_wait();
                match status {
                    Ok(None) => continue,
                    Ok(Some(code)) => {
                        let _ = proxy.send_event(UserEvent::Exited(code));
                        break;
                    }
                    Err(_) => {
                        let _ = proxy.send_event(UserEvent::Exited(1));
                        break;
                    }
                }
            }
        })
        .expect("spawn watcher thread");
}

impl Running {
    fn write(&self, bytes: &[u8]) {
        self.input.send(bytes);
    }

    fn cell_at(&self, pos: PhysicalPosition<f64>) -> Point {
        let m = self.renderer.cell_metrics();
        let p = self.renderer.padding();
        let col = ((pos.x - p[0] as f64) / m.width as f64).max(0.0) as u16;
        let row = ((pos.y - p[1] as f64) / m.height as f64).max(0.0) as u16;
        let cols = self.grid.cols.max(1);
        let rows = (self.grid.rows.len() as u16).max(1);
        Point {
            col: col.min(cols - 1),
            row: row.min(rows - 1),
        }
    }

    fn set_selection(&mut self, sel: Option<Selection>) {
        for s in self.selection.iter().chain(sel.iter()) {
            self.selection_rows.extend(s.rows());
        }
        self.selection = sel;
    }

    fn scroll(&mut self, lines: isize) {
        if lines == 0 {
            return;
        }
        self.set_selection(None);
        let _ = self
            .term
            .lock()
            .expect("terminal lock")
            .scroll_viewport(lines);
        self.window.request_redraw();
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return; // minimised
        }
        self.surface_cfg.width = size.width;
        self.surface_cfg.height = size.height;
        self.surface.configure(&self.gpu.device, &self.surface_cfg);
        let (cols, rows) = self.renderer.grid_size_for(size.width, size.height);
        let m = self.renderer.cell_metrics();
        {
            let mut t = self.term.lock().expect("terminal lock");
            if (t.cols(), t.rows()) != (cols, rows) {
                let _ = t.resize(cols, rows, (m.width, m.height));
                if let Some(pty) = &self.pty {
                    let _ = pty.lock().expect("pty lock").resize(PtySize { cols, rows });
                }
            }
        }
        // Through set_selection, so the highlighted rows are repainted even when the pixel
        // resize did not change the grid size (no full damage).
        self.set_selection(None);
        self.window.request_redraw();
    }

    fn copy(&mut self) {
        let Some(sel) = self.selection else { return };
        let text = screen::selection_text(&self.grid, &sel);
        if let Some(cb) = &mut self.clipboard {
            let _ = cb.set_text(text);
        }
    }

    fn paste(&mut self) {
        let Some(text) = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()) else {
            return;
        };
        let bracketed = self.term.lock().expect("terminal lock").bracketed_paste();
        self.write(&input::paste_bytes(&text, bracketed));
    }

    fn key(&mut self, event: &winit::event::KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        if pressed && self.notice.take().is_some() {
            // Any key dismisses the notice line; the key itself is not sent.
            self.notice_cleared = true;
            self.window.request_redraw();
            return;
        }
        if pressed && let Some(a) = input::action(self.mods, &event.logical_key, event.physical_key)
        {
            let page = self.grid.rows.len().saturating_sub(1).max(1) as isize;
            match a {
                input::Action::Copy => self.copy(),
                input::Action::Paste => self.paste(),
                input::Action::PageUp => self.scroll(-page),
                input::Action::PageDown => self.scroll(page),
            }
            return;
        }
        let text = input::printable(event.text.as_deref());
        let (key, unshifted) = input::vt_key(event.physical_key);
        let ev = KeyEvent {
            key,
            action: match (event.state, event.repeat) {
                (ElementState::Released, _) => KeyAction::Release,
                (ElementState::Pressed, true) => KeyAction::Repeat,
                (ElementState::Pressed, false) => KeyAction::Press,
            },
            mods: input::strip_altgr(input::mods(self.mods), text),
            text,
            unshifted,
        };
        let mut out = Vec::new();
        {
            let mut t = self.term.lock().expect("terminal lock");
            let _ = t.encode_key(&ev, &mut out);
            if !out.is_empty() {
                let _ = t.scroll_to_bottom();
            }
        }
        if !out.is_empty() {
            self.set_selection(None);
            self.write(&out);
            self.window.request_redraw();
        }
    }

    fn draw(&mut self) {
        // Clear before reading the state: output arriving from here on queues a new frame.
        self.pending.store(false, Ordering::Release);
        let (mut damage, title) = {
            let mut t = self.term.lock().expect("terminal lock");
            if std::mem::take(&mut self.notice_cleared) {
                t.invalidate();
            }
            let Ok(d) = t.snapshot(&mut self.grid) else {
                return;
            };
            (d, t.title())
        };
        if title != self.title {
            let shown = input::clean_title(&title);
            self.window.set_title(if shown.is_empty() {
                &self.shell_name
            } else {
                &shown
            });
            self.title = title;
        }

        // Selection: repaint rows the emulator rewrote plus rows whose highlight changed.
        let mut rows = std::mem::take(&mut self.selection_rows);
        if damage.full {
            rows = (0..self.grid.rows.len() as u16).collect();
        } else {
            rows.extend(&damage.rows);
        }
        rows.sort_unstable();
        rows.dedup();
        screen::apply_selection(&mut self.grid, self.selection.as_ref(), &rows);
        damage.rows = rows;

        if let Some(n) = &self.notice {
            screen::overlay_notice(&mut self.grid, n);
            // The shell's cursor would sit on top of the notice; hide it until dismissed.
            if self.grid.cursor.y == 0 {
                self.grid.cursor.visible = false;
            }
            if !damage.rows.contains(&0) {
                damage.rows.push(0);
            }
        }
        self.renderer.prepare(&self.grid, &damage);

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.surface_cfg);
                self.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        self.renderer
            .render(&view, self.surface_cfg.width, self.surface_cfg.height);
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match self.start(event_loop) {
            Ok(r) => {
                r.window.request_redraw();
                self.running = Some(r);
            }
            Err(e) => {
                eprintln!("term: {e}");
                self.exit_code = 1;
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Output => {
                if let Some(r) = &mut self.running {
                    if let Some(s) = &mut r.script {
                        s.last_output = std::time::Instant::now();
                    }
                    r.window.request_redraw();
                }
            }
            UserEvent::Exited(code) => {
                // The window closes with the shell, and `term` exits with its status. A failure
                // stays on screen for a moment so the user sees why it closed.
                self.exit_code = code;
                match &mut self.running {
                    Some(r) if code != 0 => {
                        r.notice = Some(format!("shell exited with code {code}"));
                        r.window.request_redraw();
                        let at = std::time::Instant::now() + EXIT_NOTICE;
                        self.close_at = Some(at);
                        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(at));
                    }
                    _ => event_loop.exit(),
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(at) = self.close_at {
            if std::time::Instant::now() >= at {
                event_loop.exit();
            } else {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(at));
            }
            return;
        }
        let Some(r) = &mut self.running else { return };
        let Some(script) = &mut r.script else { return };
        match script.next(std::time::Instant::now()) {
            capture::Step::Wait(until) => {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(until));
            }
            capture::Step::Type(bytes) => {
                r.write(&bytes);
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                    std::time::Instant::now() + capture::SETTLE,
                ));
            }
            capture::Step::Capture => {
                let out = script.out.clone();
                r.draw();
                let size = (r.surface_cfg.width, r.surface_cfg.height);
                if let Err(e) = capture::save_png(
                    &r.gpu.device,
                    &r.gpu.queue,
                    &mut r.renderer,
                    r.surface_cfg.format,
                    size,
                    &out,
                ) {
                    eprintln!("term: capture failed: {e}");
                    self.exit_code = 1;
                }
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = &mut self.running else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => r.draw(),
            WindowEvent::Resized(size) => r.resize(size),
            WindowEvent::Focused(focused) => {
                r.renderer.set_cursor_hollow(!focused);
                r.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => r.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => r.key(&event),
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                r.write(text.as_bytes());
                r.window.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y * 3.0) as isize,
                    MouseScrollDelta::PixelDelta(p) => {
                        r.scroll_px -= p.y;
                        let h = r.renderer.cell_metrics().height as f64;
                        let l = (r.scroll_px / h).trunc();
                        r.scroll_px -= l * h;
                        l as isize
                    }
                };
                r.scroll(lines);
            }
            WindowEvent::CursorMoved { position, .. } => {
                r.pointer = position;
                if r.selecting {
                    let head = r.cell_at(position);
                    if let Some(s) = r.selection
                        && s.head != head
                    {
                        r.set_selection(Some(Selection { head, ..s }));
                        r.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    let at = r.cell_at(r.pointer);
                    r.selecting = true;
                    r.set_selection(Some(Selection {
                        anchor: at,
                        head: at,
                    }));
                    r.window.request_redraw();
                }
                ElementState::Released => {
                    r.selecting = false;
                    // A click without a drag selects nothing.
                    if r.selection.is_some_and(|s| s.anchor == s.head) {
                        r.set_selection(None);
                        r.window.request_redraw();
                    }
                }
            },
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => r.paste(),
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match capture::parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!(
                "term: {e}
usage: term [--config PATH] [--capture OUT.png] [--type TEXT]                  [--command PROGRAM ARGS...]"
            );
            std::process::exit(2);
        }
    };
    let loaded = match opts.config.clone().or_else(term_config::default_path) {
        Some(path) => term_config::load(&path),
        None => Loaded::default(),
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("term: cannot start the window system: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App {
        loaded,
        opts,
        proxy: event_loop.create_proxy(),
        running: None,
        exit_code: 0,
        close_at: None,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("term: {e}");
        app.exit_code = 1;
    }
    std::process::exit(app.exit_code);
}
