//! Scripted runs for living documentation (`scripts/screenshots.sh`, T8): the real app, a
//! fixed command, optional typed input, and a PNG of the window's frame once output settles.
//!
//! Flags: `--config PATH`, `--type TEXT` (escapes `\r` `\n` `\e` `\\`), `--capture OUT.png`,
//! `--command PROGRAM [ARGS...]` (must be last).
use std::time::{Duration, Instant};

use term_render::Renderer;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Options {
    pub config: Option<std::path::PathBuf>,
    pub command: Option<term_pty::CommandSpec>,
    pub capture: Option<std::path::PathBuf>,
    pub typed: Option<Vec<u8>>,
}

pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut i = 0;
    while i < args.len() {
        let next = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--config" => o.config = Some(next(i)?.into()),
            "--capture" => o.capture = Some(next(i)?.into()),
            "--type" => o.typed = Some(unescape(&next(i)?)),
            "--command" => {
                let program = next(i)?;
                o.command = Some(term_pty::CommandSpec {
                    program,
                    args: args[i + 2..].to_vec(),
                });
                return Ok(o);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
        i += 2;
    }
    Ok(o)
}

fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut b = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            continue;
        }
        match chars.next() {
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('e') => out.push(0x1b),
            Some('\\') => out.push(b'\\'),
            Some(other) => {
                out.push(b'\\');
                let mut b = [0; 4];
                out.extend_from_slice(other.encode_utf8(&mut b).as_bytes());
            }
            None => out.push(b'\\'),
        }
    }
    out
}

/// Output must be quiet this long before input is typed or the frame captured.
pub const SETTLE: Duration = Duration::from_millis(1200);
/// Give up waiting for quiet output after this long (a busy prompt, a clock...).
pub const MAX_WAIT: Duration = Duration::from_secs(20);

/// Where a scripted run is.
pub struct Script {
    pub typed: Option<Vec<u8>>,
    pub out: std::path::PathBuf,
    pub last_output: Instant,
    pub started: Instant,
}

pub enum Step {
    Wait(Instant),
    Type(Vec<u8>),
    Capture,
}

impl Script {
    pub fn next(&mut self, now: Instant) -> Step {
        let settled = now.duration_since(self.last_output) >= SETTLE
            || now.duration_since(self.started) >= MAX_WAIT;
        if !settled {
            return Step::Wait(self.last_output + SETTLE);
        }
        match self.typed.take() {
            Some(t) => {
                self.last_output = now;
                self.started = now;
                Step::Type(t)
            }
            None => Step::Capture,
        }
    }
}

/// Render the current instances offscreen at `width`×`height` and write them as a PNG.
pub fn save_png(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    path: &std::path::Path,
) -> Result<(), String> {
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    renderer.render(&target.create_view(&Default::default()), width, height);
    let bytes_per_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture readback"),
        size: (bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
    let bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let row = &data[(y * bytes_per_row) as usize..][..(width * 4) as usize];
        for &[a, b, c, _] in row.as_chunks::<4>().0 {
            let (r, g, bl) = if bgra { (c, b, a) } else { (a, b, c) };
            rgba.extend_from_slice(&[r, g, bl, 255]);
        }
    }
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgba))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn command_takes_everything_after_it() {
        let o = parse_args(&s(&[
            "--capture",
            "a.png",
            "--type",
            "ls\\r",
            "--command",
            "bash",
            "--norc",
            "-i",
        ]))
        .unwrap();
        assert_eq!(o.capture.unwrap().to_str(), Some("a.png"));
        assert_eq!(o.typed.unwrap(), b"ls\r");
        let c = o.command.unwrap();
        assert_eq!((c.program.as_str(), c.args), ("bash", s(&["--norc", "-i"])));
    }

    #[test]
    fn unknown_or_incomplete_flags_are_errors() {
        assert!(parse_args(&s(&["--bogus"])).is_err());
        assert!(parse_args(&s(&["--capture"])).is_err());
        assert_eq!(parse_args(&[]).unwrap(), Options::default());
    }

    #[test]
    fn escapes() {
        assert_eq!(unescape("a\\eb\\\\c\\n\\x"), b"a\x1bb\\c\n\\x");
    }

    #[test]
    fn script_types_after_quiet_then_captures_after_quiet() {
        let t0 = Instant::now();
        let mut sc = Script {
            typed: Some(b"x".to_vec()),
            out: "o.png".into(),
            last_output: t0,
            started: t0,
        };
        assert!(matches!(sc.next(t0), Step::Wait(_)));
        let t1 = t0 + SETTLE;
        assert!(matches!(sc.next(t1), Step::Type(_)));
        assert!(
            matches!(sc.next(t1), Step::Wait(_)),
            "typing restarts the quiet timer"
        );
        assert!(matches!(sc.next(t1 + SETTLE), Step::Capture));
    }
}
