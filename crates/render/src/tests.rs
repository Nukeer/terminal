//! Headless render test (T5): draw a known grid offscreen and check pixels.
//!
//! Needs a GPU adapter (hardware or software: WARP on Windows, lavapipe on Linux). Without one
//! the test fails — set `TERM_SKIP_GPU_TESTS=1` to skip it explicitly; it never skips silently.
use super::*;
use term_vt::Terminal;

const W: u32 = 320;
const H: u32 = 120;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn gpu() -> Option<Gpu> {
    if std::env::var_os("TERM_SKIP_GPU_TESTS").is_some() {
        eprintln!("TERM_SKIP_GPU_TESTS set: skipping GPU test");
        return None;
    }
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    Some(
        pollster::block_on(Gpu::new(instance, None))
            .expect("GPU adapter (or set TERM_SKIP_GPU_TESTS=1)"),
    )
}

fn raster() -> SwashRasterizer {
    let family = if cfg!(windows) {
        "Consolas"
    } else {
        "monospace"
    };
    SwashRasterizer::from_system(family, 12.0, 1.0).expect("a system monospace font")
}

/// Render the terminal's grid and return RGBA pixels (row-major, `W*H*4`).
fn render(gpu: &Gpu, r: &mut Renderer, term: &mut Terminal) -> Vec<u8> {
    let mut grid = GridSnapshot::default();
    let damage = term.snapshot(&mut grid).unwrap();
    r.prepare(&grid, &damage);

    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    r.render(&target.create_view(&Default::default()), W, H);

    let bytes_per_row = (W * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (bytes_per_row * H) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(H),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map readback"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped range");
    let mut out = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        let start = (y * bytes_per_row) as usize;
        out.extend_from_slice(&data[start..start + (W * 4) as usize]);
    }
    out
}

fn pixel(px: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * W + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2]]
}

/// Centre pixel of cell (col, row).
fn cell_center(r: &Renderer, col: u32, row: u32) -> (u32, u32) {
    let m = r.cell_metrics();
    let p = r.padding();
    (
        p[0] as u32 + col * m.width + m.width / 2,
        p[1] as u32 + row * m.height + m.height / 2,
    )
}

#[test]
fn known_grid_renders_expected_pixels() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer::new(&gpu.device, &gpu.queue, FORMAT, Box::new(raster()));
    let (cols, rows) = r.grid_size_for(W, H);
    let mut term = Terminal::new(cols, rows, 0).unwrap();
    // Cell (0,0): red background. Cell (2,0): full block in green. Cell (4,0): letter H.
    term.feed(b"\x1b[41m \x1b[0m \x1b[32m\xe2\x96\x88\x1b[0m H");
    // Move the cursor away so it does not paint over the cells under test.
    term.feed(b"\x1b[3;10H");
    let px = render(&gpu, &mut r, &mut term);

    let mut grid = GridSnapshot::default();
    term.snapshot(&mut grid).unwrap();
    let bg = grid.default_bg;
    let rgb = |c: Rgb| [c.r, c.g, c.b];
    // Expected colours come from the emulator itself (palette-dependent, e.g. red = #CC6666).
    let red = grid.rows[0].cells[0].bg;
    let green = grid.rows[0].cells[2].fg;
    assert_ne!(red, bg, "SGR 41 must change the cell background");

    let (x, y) = cell_center(&r, 0, 0);
    assert_eq!(pixel(&px, x, y), rgb(red), "cell 0 background");

    let m = r.cell_metrics();
    let p = r.padding();
    // The procedural full block must cover its cell to the edges (corners included).
    let x0 = p[0] as u32 + 2 * m.width;
    let y0 = p[1] as u32;
    for (cx, cy) in [(x0, y0), (x0 + m.width - 1, y0 + m.height - 1)] {
        assert_eq!(
            pixel(&px, cx, cy),
            rgb(green),
            "block corner ({cx},{cy}) must be fully covered"
        );
    }

    // The letter H draws some foreground pixels inside its cell, and leaves background too.
    let hx = p[0] as u32 + 4 * m.width;
    let mut ink = 0;
    let mut paper = 0;
    for yy in y0..y0 + m.height {
        for xx in hx..hx + m.width {
            if pixel(&px, xx, yy) == [bg.r, bg.g, bg.b] {
                paper += 1;
            } else {
                ink += 1;
            }
        }
    }
    assert!(ink > 0, "glyph H rendered no pixels");
    assert!(
        paper > ink,
        "glyph H covered most of its cell ({ink} ink / {paper} paper)"
    );

    // An untouched cell shows the default background.
    let (x, y) = cell_center(&r, cols as u32 - 1, rows as u32 - 1);
    assert_eq!(pixel(&px, x, y), [bg.r, bg.g, bg.b]);
}

#[test]
fn unchanged_frame_rebuilds_nothing_but_still_draws() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer::new(&gpu.device, &gpu.queue, FORMAT, Box::new(raster()));
    let mut term = Terminal::new(10, 3, 0).unwrap();
    term.feed(b"abc");
    let first = render(&gpu, &mut r, &mut term);
    let atlas_after_first = r.atlas.len();
    let second = render(&gpu, &mut r, &mut term);
    assert_eq!(first, second, "same grid, same pixels");
    assert_eq!(r.atlas.len(), atlas_after_first, "no glyph re-rasterized");
}

#[test]
fn unfocused_cursor_is_an_outline() {
    let Some(gpu) = gpu() else { return };
    let mut r = Renderer::new(&gpu.device, &gpu.queue, FORMAT, Box::new(raster()));
    let (cols, rows) = r.grid_size_for(W, H);
    let mut term = Terminal::new(cols, rows, 0).unwrap();
    term.feed(b"\x1b[2;3H"); // cursor on an empty cell (col 2, row 1)
    let mut grid = GridSnapshot::default();
    term.snapshot(&mut grid).unwrap();
    term.invalidate();
    let (fg, bg) = (grid.default_fg, grid.default_bg);
    let rgb = |c: Rgb| [c.r, c.g, c.b];
    let m = r.cell_metrics();
    let p = r.padding();
    let (x0, y0) = (p[0] as u32 + 2 * m.width, p[1] as u32 + m.height);
    let (cx, cy) = cell_center(&r, 2, 1);

    let solid = render(&gpu, &mut r, &mut term);
    assert_eq!(pixel(&solid, cx, cy), rgb(fg), "focused: block cursor");

    r.set_cursor_hollow(true);
    let hollow = render(&gpu, &mut r, &mut term);
    assert_eq!(
        pixel(&hollow, cx, cy),
        rgb(bg),
        "unfocused: centre stays background"
    );
    assert_eq!(
        pixel(&hollow, x0 + m.width / 2, y0),
        rgb(fg),
        "unfocused: top edge drawn"
    );
}

/// The font fallback chain that replaced fontdb's generic family (it broke Linux CI): an
/// unknown family falls back and is reported, "monospace" falls back silently, and an
/// installed family is used as asked. The reported name drives the app's notice line (FR8).
#[test]
fn font_fallback_reports_only_a_missing_named_family() {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let unknown = SwashRasterizer::from_db(&db, "No Such Family 7c1e", 12.0, 1.0)
        .expect("falls back to an installed monospace face");
    assert_eq!(unknown.missing_family(), Some("No Such Family 7c1e"));

    let generic = SwashRasterizer::from_db(&db, "monospace", 12.0, 1.0)
        .expect("generic name resolves to an installed monospace face");
    assert_eq!(
        generic.missing_family(),
        None,
        "generic name is not 'missing'"
    );

    let installed = crate::raster::MONOSPACE_FAMILIES
        .iter()
        .find(|f| {
            db.faces()
                .any(|face| face.families.iter().any(|(n, _)| n == *f))
        })
        .expect("CI and dev machines have one of the known monospace families");
    let named = SwashRasterizer::from_db(&db, installed, 12.0, 1.0).unwrap();
    assert_eq!(named.missing_family(), None, "{installed} is installed");
}
