//! `term-bench`: throughput, latency and idle cost of the terminal pipeline (FR9,
//! `contracts/bench-report.md`). Writes `bench/report.json`; `scripts/check-bench.sh` gates it.
//!
//! What runs is the app's pipeline without the window: a child process behind the real
//! pseudoterminal → reader thread → libghostty-vt → snapshot → GPU renderer (offscreen).
//!
//! Usage: `term-bench [--out PATH] [--quick]`
//! (`--child-cat` / `--child-echo` / `--child-idle` are the child modes it spawns itself in.)
mod corpus;
mod sys;

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use term_pty::{CommandSpec, Pty, PtySize};
use term_render::{Gpu, Renderer, SwashRasterizer};
use term_vt::{GridSnapshot, Key, KeyAction, KeyEvent, Mods, Terminal};

const COLS: u16 = 120;
const ROWS: u16 = 40;
const FRAME: Duration = Duration::from_micros(16_667);
const LATENCY_EVENTS: usize = 1000;
const LATENCY_WARMUP: usize = 50;
const IDLE_SECS: u64 = 5;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--child-cat") => child_cat(args.get(1).map(String::as_str) == Some("--quick")),
        Some("--child-echo") => child_echo(),
        Some("--child-idle") => {
            std::thread::sleep(Duration::from_secs(3600));
            Ok(())
        }
        _ => run(&args),
    };
    if let Err(e) = result {
        eprintln!("term-bench: {e}");
        std::process::exit(1);
    }
}

type Res<T> = Result<T, String>;

fn child_cat(quick: bool) -> Res<()> {
    let data = corpus::generate(if quick {
        corpus::SIZE / 16
    } else {
        corpus::SIZE
    });
    let mut out = std::io::stdout().lock();
    for chunk in data.chunks(64 * 1024) {
        out.write_all(chunk).map_err(|e| e.to_string())?;
    }
    write!(out, "\x1b[0m\r\n{}\r\n", corpus::END_MARKER).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    // Keep the pseudoterminal open until the harness has read everything.
    std::thread::sleep(Duration::from_secs(30));
    Ok(())
}

fn child_echo() -> Res<()> {
    sys::raw_stdin();
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut b = [0u8; 64];
    loop {
        let n = input.read(&mut b).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&b[..n]).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
}

/// A child behind a pseudoterminal, its output fed to a shared terminal by a reader thread.
struct Session {
    pty: Pty,
    term: Arc<Mutex<Terminal>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// Bytes fed so far.
    fed: Arc<AtomicU64>,
    /// Set when the end marker went through.
    done: Arc<AtomicBool>,
    /// One message per read, so the latency loop can wait without spinning.
    wake: mpsc::Receiver<()>,
}

impl Session {
    fn start(mode: &[&str]) -> Res<Session> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = CommandSpec {
            program: exe.to_string_lossy().into_owned(),
            args: mode.iter().map(|s| s.to_string()).collect(),
        };
        let pty = Pty::spawn(
            Some(&cmd),
            PtySize {
                cols: COLS,
                rows: ROWS,
            },
        )
        .map_err(|e| e.to_string())?;
        let term = Arc::new(Mutex::new(
            Terminal::new(COLS, ROWS, 10_000).map_err(|e| e.to_string())?,
        ));
        let writer = Arc::new(Mutex::new(pty.writer().map_err(|e| e.to_string())?));
        let fed = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let (tx, wake) = mpsc::channel();
        let mut reader = pty.reader().map_err(|e| e.to_string())?;
        let (t, w, f, d) = (term.clone(), writer.clone(), fed.clone(), done.clone());
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            // Marker search must survive a marker split across two reads.
            let marker = corpus::END_MARKER.as_bytes();
            let mut tail: Vec<u8> = Vec::new();
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let replies = {
                    let mut t = t.lock().expect("terminal lock");
                    t.feed(&buf[..n]);
                    t.take_replies()
                };
                if !replies.is_empty() {
                    let _ = w.lock().expect("writer lock").write_all(&replies);
                }
                f.fetch_add(n as u64, Ordering::Relaxed);
                tail.extend_from_slice(&buf[..n]);
                if tail.windows(marker.len()).any(|win| win == marker) {
                    d.store(true, Ordering::Release);
                }
                let keep = tail.len().saturating_sub(marker.len());
                tail.drain(..keep);
                if tx.send(()).is_err() {
                    break;
                }
            }
        });
        Ok(Session {
            pty,
            term,
            writer,
            fed,
            done,
            wake,
        })
    }
}

/// Offscreen GPU target the size of the grid.
struct Frame {
    gpu: Gpu,
    renderer: Renderer,
    target: wgpu::Texture,
    width: u32,
    height: u32,
}

impl Frame {
    fn new() -> Res<Frame> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let gpu = pollster::block_on(Gpu::new(instance, None)).map_err(|e| e.to_string())?;
        let cfg = term_config::Config::default();
        let raster = SwashRasterizer::from_system(&cfg.font_family, cfg.font_size, 1.0)
            .map_err(|e| e.to_string())?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let renderer = Renderer::new(&gpu.device, &gpu.queue, format, Box::new(raster));
        let m = renderer.cell_metrics();
        let p = renderer.padding();
        let width = COLS as u32 * m.width + 2 * p[0] as u32;
        let height = ROWS as u32 * m.height + 2 * p[1] as u32;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bench target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Ok(Frame {
            gpu,
            renderer,
            target,
            width,
            height,
        })
    }

    /// Snapshot, rebuild damaged rows, draw, and wait until the GPU has finished the frame.
    /// Returns whether anything on screen changed.
    fn draw(&mut self, term: &Mutex<Terminal>, grid: &mut GridSnapshot) -> bool {
        let damage = {
            let mut t = term.lock().expect("terminal lock");
            t.snapshot(grid).unwrap_or_default()
        };
        self.renderer.prepare(grid, &damage);
        let view = self.target.create_view(&Default::default());
        self.renderer.render(&view, self.width, self.height);
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        !damage.is_empty()
    }
}

struct Throughput {
    mbps: f64,
    bytes: u64,
    frames: u32,
}

/// Corpus through the pseudoterminal at full speed, one frame per 16.7 ms like the app.
fn throughput(frame: &mut Frame, quick: bool) -> Res<Throughput> {
    let expected = if quick {
        corpus::SIZE / 16
    } else {
        corpus::SIZE
    };
    let mode: &[&str] = if quick {
        &["--child-cat", "--quick"]
    } else {
        &["--child-cat"]
    };
    let s = Session::start(mode)?;
    let mut grid = GridSnapshot::default();
    let started = Instant::now();
    let mut frames = 0;
    let limit = Duration::from_secs(600);
    while !s.done.load(Ordering::Acquire) {
        if started.elapsed() > limit {
            return Err(format!(
                "throughput: end marker not seen after {limit:?} ({} bytes fed)",
                s.fed.load(Ordering::Relaxed)
            ));
        }
        std::thread::sleep(FRAME);
        frame.draw(&s.term, &mut grid);
        frames += 1;
    }
    frame.draw(&s.term, &mut grid);
    let secs = started.elapsed().as_secs_f64();
    drop(s);
    // Rate over the corpus size: ConPTY re-renders output, so the bytes the terminal receives
    // differ from the corpus; the work requested of the pipeline is the corpus.
    Ok(Throughput {
        mbps: expected as f64 / (1024.0 * 1024.0) / secs,
        bytes: expected as u64,
        frames,
    })
}

/// The same corpus fed straight into the emulator (no pseudoterminal), one frame per 16.7 ms
/// of work: what this program costs, separated from what ConPTY/the kernel cost.
fn vt_throughput(frame: &mut Frame, quick: bool) -> Res<f64> {
    let data = corpus::generate(if quick {
        corpus::SIZE / 16
    } else {
        corpus::SIZE
    });
    let term = Mutex::new(Terminal::new(COLS, ROWS, 10_000).map_err(|e| e.to_string())?);
    let mut grid = GridSnapshot::default();
    let started = Instant::now();
    let mut next_frame = started + FRAME;
    for chunk in data.chunks(64 * 1024) {
        term.lock().expect("terminal lock").feed(chunk);
        if Instant::now() >= next_frame {
            frame.draw(&term, &mut grid);
            // From now, not `+= FRAME`: when a frame takes longer than FRAME (software GPU on
            // the Windows CI runner, ~60 ms), a fixed schedule falls behind and then draws
            // after every chunk, so the number measured the renderer, not the emulator
            // (1 MiB/s there). The app never catches up on missed frames either.
            next_frame = Instant::now() + FRAME;
        }
    }
    frame.draw(&term, &mut grid);
    Ok(data.len() as f64 / (1024.0 * 1024.0) / started.elapsed().as_secs_f64())
}

/// Key event → bytes to the echo child → echo parsed → frame drawn and finished on the GPU.
fn latency(frame: &mut Frame) -> Res<Latency> {
    let s = Session::start(&["--child-echo"])?;
    let mut grid = GridSnapshot::default();
    // Let the child switch to raw mode and the startup output settle.
    std::thread::sleep(Duration::from_millis(500));
    while s.wake.try_recv().is_ok() {}
    frame.draw(&s.term, &mut grid);

    let mut samples = Vec::with_capacity(LATENCY_EVENTS);
    let mut pipeline = Vec::with_capacity(LATENCY_EVENTS);
    for i in 0..LATENCY_EVENTS + LATENCY_WARMUP {
        let c = (b'a' + (i % 26) as u8) as char;
        let text = c.to_string();
        let t0 = Instant::now();
        let mut bytes = Vec::new();
        s.term
            .lock()
            .expect("terminal lock")
            .encode_key(
                &KeyEvent {
                    key: Key::letter(c).unwrap_or(Key::UNIDENTIFIED),
                    action: KeyAction::Press,
                    mods: Mods::default(),
                    text: Some(&text),
                    unshifted: c as u32,
                },
                &mut bytes,
            )
            .map_err(|e| e.to_string())?;
        s.writer
            .lock()
            .expect("writer lock")
            .write_all(&bytes)
            .map_err(|e| e.to_string())?;
        // Wait until the echo changed the screen, and that frame is drawn. (Cursor motion is
        // not a usable signal: in the last column the cursor stays put, pending the wrap.)
        let echoed = loop {
            s.wake
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| format!("latency: no echo for key {i} within 5 s"))?;
            let woke = Instant::now();
            if frame.draw(&s.term, &mut grid) {
                break woke;
            }
        };
        if i >= LATENCY_WARMUP {
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
            pipeline.push(echoed.elapsed().as_secs_f64() * 1000.0);
        }
    }
    drop(s);
    let pct = |v: &mut Vec<f64>, p: f64| {
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * p).round() as usize]
    };
    Ok(Latency {
        p50: pct(&mut samples, 0.50),
        p99: pct(&mut samples, 0.99),
        pipeline_p50: pct(&mut pipeline, 0.50),
        pipeline_p99: pct(&mut pipeline, 0.99),
    })
}

struct Latency {
    p50: f64,
    p99: f64,
    /// Echo bytes read → frame finished on the GPU: this program's share of `p50`/`p99`.
    pipeline_p50: f64,
    pipeline_p99: f64,
}

/// The pipeline with an idle child: resident memory and CPU share over `IDLE_SECS`.
fn idle(frame: &mut Frame) -> Res<(f64, f64)> {
    let s = Session::start(&["--child-idle"])?;
    let mut grid = GridSnapshot::default();
    frame.draw(&s.term, &mut grid);
    std::thread::sleep(Duration::from_millis(500));
    let (cpu0, t0) = (sys::cpu_time(), Instant::now());
    // The app renders on demand: with no output, nothing wakes the loop. Model that: only
    // draw when the reader reports output.
    while t0.elapsed() < Duration::from_secs(IDLE_SECS) {
        if s.wake.recv_timeout(Duration::from_millis(100)).is_ok() {
            frame.draw(&s.term, &mut grid);
        }
    }
    let cpu = (sys::cpu_time() - cpu0).as_secs_f64() / t0.elapsed().as_secs_f64() * 100.0;
    let rss = sys::rss_bytes() as f64 / (1024.0 * 1024.0);
    let mut pty = s.pty;
    let _ = pty.try_wait();
    Ok((rss, cpu))
}

fn git_commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

fn run(args: &[String]) -> Res<()> {
    let mut out = "bench/report.json".to_string();
    let mut quick = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().ok_or("--out needs a path")?.clone(),
            "--quick" => quick = true,
            other => {
                return Err(format!(
                    "unknown argument {other:?} (usage: term-bench [--out PATH] [--quick])"
                ));
            }
        }
    }

    // Idle first: before the 64 MiB corpus exists anywhere in this process, so the resident
    // figure is the pipeline's own (and macOS's peak-based figure is not inflated by it).
    let mut frame = Frame::new()?;
    eprintln!("term-bench: idle ({IDLE_SECS} s)");
    let (rss, cpu) = idle(&mut frame)?;
    eprintln!("  {rss:.1} MiB resident, {cpu:.2} % CPU");

    eprintln!("term-bench: checking corpus checksum");
    if !quick {
        let sum = corpus::fnv1a(&corpus::generate(corpus::SIZE));
        if sum != corpus::CHECKSUM {
            return Err(format!(
                "corpus checksum {sum:#018x} != committed {:#018x}",
                corpus::CHECKSUM
            ));
        }
    }
    eprintln!(
        "term-bench: throughput ({} MiB corpus)",
        if quick { 4 } else { 64 }
    );
    let tp = throughput(&mut frame, quick)?;
    eprintln!(
        "  {:.1} MiB/s ({} bytes, {} frames)",
        tp.mbps, tp.bytes, tp.frames
    );
    let vt_mbps = vt_throughput(&mut frame, quick)?;
    eprintln!("  emulator alone: {vt_mbps:.1} MiB/s");
    eprintln!("term-bench: latency ({LATENCY_EVENTS} keys)");
    let lat = latency(&mut frame)?;
    eprintln!(
        "  p50 {:.2} ms, p99 {:.2} ms (pipeline share: p50 {:.2} ms, p99 {:.2} ms)",
        lat.p50, lat.p99, lat.pipeline_p50, lat.pipeline_p99
    );
    let info = frame.gpu.adapter.get_info();
    let notes = format!(
        "pipeline without window: pty child -> libghostty-vt -> snapshot -> wgpu offscreen ({:?} {}). \
         latency = key event to GPU frame finished, in-process; excludes compositor and display. \
         idle = this process with an idle child{}{}",
        info.backend,
        info.name.replace('"', "'"),
        if cfg!(target_os = "macos") {
            "; macOS rss is the peak (getrusage)"
        } else {
            ""
        },
        if quick {
            "; QUICK run (4 MiB corpus): not comparable to baseline"
        } else {
            ""
        },
    );
    let json = report_json(&ReportFields {
        commit: git_commit(),
        os: std::env::consts::OS.to_string(),
        throughput_mbps: tp.mbps,
        latency_p50_ms: lat.p50,
        latency_p99_ms: lat.p99,
        idle_rss_mb: rss,
        idle_cpu_pct: cpu,
        vt_throughput_mbps: vt_mbps,
        latency_pipeline_p50_ms: lat.pipeline_p50,
        latency_pipeline_p99_ms: lat.pipeline_p99,
        notes,
    });
    if let Some(dir) = std::path::Path::new(&out).parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, json).map_err(|e| format!("{out}: {e}"))?;
    eprintln!("term-bench: wrote {out}");
    Ok(())
}

struct ReportFields {
    commit: String,
    os: String,
    throughput_mbps: f64,
    latency_p50_ms: f64,
    latency_p99_ms: f64,
    idle_rss_mb: f64,
    idle_cpu_pct: f64,
    vt_throughput_mbps: f64,
    latency_pipeline_p50_ms: f64,
    latency_pipeline_p99_ms: f64,
    notes: String,
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn report_json(r: &ReportFields) -> String {
    let n = |v: f64| format!("{:.3}", if v.is_finite() { v } else { -1.0 });
    let fields = [
        ("schema", "1".to_string()),
        ("commit", json_str(&r.commit)),
        ("os", json_str(&r.os)),
        ("throughput_mbps", n(r.throughput_mbps)),
        ("latency_p50_ms", n(r.latency_p50_ms)),
        ("latency_p99_ms", n(r.latency_p99_ms)),
        ("idle_rss_mb", n(r.idle_rss_mb)),
        ("idle_cpu_pct", n(r.idle_cpu_pct)),
        ("vt_throughput_mbps", n(r.vt_throughput_mbps)),
        ("latency_pipeline_p50_ms", n(r.latency_pipeline_p50_ms)),
        ("latency_pipeline_p99_ms", n(r.latency_pipeline_p99_ms)),
        ("notes", json_str(&r.notes)),
    ];
    let body: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("  \"{k}\": {v}"))
        .collect();
    format!(
        "{{
{}
}}
",
        body.join(
            ",
"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_every_contract_key_and_escapes_notes() {
        let j = report_json(&ReportFields {
            commit: "abc".into(),
            os: "linux".into(),
            throughput_mbps: 1.5,
            latency_p50_ms: 2.0,
            latency_p99_ms: 3.0,
            idle_rss_mb: 40.0,
            idle_cpu_pct: 0.1,
            vt_throughput_mbps: 100.0,
            latency_pipeline_p50_ms: 0.5,
            latency_pipeline_p99_ms: 0.9,
            notes: "a \"quoted\" \\ note".into(),
        });
        for k in [
            "\"schema\": 1",
            "\"throughput_mbps\": 1.500",
            "\"latency_p50_ms\": 2.000",
            "\"latency_p99_ms\": 3.000",
            "\"idle_rss_mb\": 40.000",
            "\"idle_cpu_pct\": 0.100",
            "\"os\": \"linux\"",
            "\"vt_throughput_mbps\": 100.000",
            "\"latency_pipeline_p50_ms\": 0.500",
        ] {
            assert!(j.contains(k), "missing {k} in {j}");
        }
        assert!(j.contains(r#"a \"quoted\" \\ note"#));
    }

    #[test]
    fn non_finite_numbers_are_written_as_failing_values() {
        let j = report_json(&ReportFields {
            commit: String::new(),
            os: "linux".into(),
            throughput_mbps: f64::NAN,
            latency_p50_ms: 0.0,
            latency_p99_ms: 0.0,
            idle_rss_mb: 0.0,
            idle_cpu_pct: 0.0,
            vt_throughput_mbps: 0.0,
            latency_pipeline_p50_ms: 0.0,
            latency_pipeline_p99_ms: 0.0,
            notes: String::new(),
        });
        // check-bench.sh refuses negatives, so a NaN can never pass as a measurement.
        assert!(j.contains("\"throughput_mbps\": -1.000"));
    }
}
