//! GPU (Graphics Processing Unit) renderer for the terminal grid (`contracts/render.md`,
//! ADR 0002).
//!
//! Per frame: rows reported as damaged by `term-vt` are rebuilt into per-row instance lists
//! (glyphs missing from the atlas are rasterized and uploaded once), then everything is drawn
//! with two instanced draw calls — backgrounds, then glyphs. Nothing else happens per cell.
pub mod atlas;
pub mod boxdraw;
pub mod raster;

use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use term_vt::{CellFlags, Damage, GridSnapshot, Rgb, Width};

use atlas::{Atlas, AtlasEntry, AtlasKey};
pub use raster::{CellMetrics, FontError, GlyphBitmap, GlyphKey, GlyphRasterizer, SwashRasterizer};

const ATLAS_SIZE: u32 = 2048;
/// Render targets are non-sRGB so terminal colours (sRGB values) pass through unchanged.
pub const PREFERRED_FORMATS: &[wgpu::TextureFormat] = &[
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgba8Unorm,
];

#[derive(Debug)]
pub enum RenderError {
    NoAdapter(String),
    Device(String),
    Surface(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::NoAdapter(e) => write!(f, "no GPU adapter: {e}"),
            RenderError::Device(e) => write!(f, "GPU device error: {e}"),
            RenderError::Surface(e) => write!(f, "surface error: {e}"),
        }
    }
}
impl std::error::Error for RenderError {}

/// Cost of one frame, read by the benchmark harness.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStats {
    /// CPU time spent preparing and encoding the frame.
    pub cpu_ms: f32,
    pub bg_instances: u32,
    pub glyph_instances: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    viewport: [f32; 2],
    cell: [f32; 2],
    padding: [f32; 2],
    atlas_size: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
struct BgInstance {
    cell: [f32; 2],
    span: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
struct GlyphInstance {
    cell: [f32; 2],
    offset: [f32; 2],
    size: [f32; 2],
    uv_origin: [f32; 2],
    color: [f32; 4],
}

#[derive(Default, Clone)]
struct RowInstances {
    bg: Vec<BgInstance>,
    glyphs: Vec<GlyphInstance>,
}

fn rgba(c: Rgb) -> [f32; 4] {
    [
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        1.0,
    ]
}

fn dim(c: Rgb) -> Rgb {
    Rgb {
        r: c.r / 2,
        g: c.g / 2,
        b: c.b / 2,
    }
}

/// Device + queue pair; `Renderer` only borrows a context, so the app decides how it is made.
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Pick a high-performance adapter compatible with `surface` (or any, when `None`).
    /// Falls back to a software adapter (e.g. WARP on Windows) when no hardware one exists.
    pub async fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Gpu, RenderError> {
        let mut opts = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = match instance.request_adapter(&opts).await {
            Ok(a) => a,
            Err(_) => {
                opts.force_fallback_adapter = true;
                instance
                    .request_adapter(&opts)
                    .await
                    .map_err(|e| RenderError::NoAdapter(e.to_string()))?
            }
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("term"),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| RenderError::Device(e.to_string()))?;
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    bg_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    globals: wgpu::Buffer,
    atlas_texture: wgpu::Texture,
    bg_buffer: wgpu::Buffer,
    glyph_buffer: wgpu::Buffer,

    atlas: Atlas,
    raster: Box<dyn GlyphRasterizer>,
    metrics: CellMetrics,
    padding: [f32; 2],
    rows: Vec<RowInstances>,
    clear: Rgb,
    last_cursor: Option<(u16, u16)>,
    /// Unfocused window: outline the cursor cell instead of inverting it (`ux-design.md`).
    cursor_hollow: bool,
    bg_count: u32,
    glyph_count: u32,
}

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        raster: Box<dyn GlyphRasterizer>,
    ) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("term shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("term bind layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let atlas_view = atlas_texture.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("term bind group"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("term pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });

        let bg_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let glyph_attrs = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4
        ];
        let make =
            |label: &str, vs: &str, fs: &str, stride: usize, attrs: &[wgpu::VertexAttribute]| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: stride as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: attrs,
                        })],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let bg_pipeline = make(
            "bg pipeline",
            "vs_bg",
            "fs_bg",
            std::mem::size_of::<BgInstance>(),
            &bg_attrs,
        );
        let glyph_pipeline = make(
            "glyph pipeline",
            "vs_glyph",
            "fs_glyph",
            std::mem::size_of::<GlyphInstance>(),
            &glyph_attrs,
        );

        let metrics = raster.metrics();
        let r = Renderer {
            device: device.clone(),
            queue: queue.clone(),
            bg_pipeline,
            glyph_pipeline,
            bind_group,
            globals,
            atlas_texture,
            bg_buffer: Self::instance_buffer(device, "bg instances", 4096),
            glyph_buffer: Self::instance_buffer(device, "glyph instances", 4096),
            atlas: Atlas::new(ATLAS_SIZE),
            raster,
            metrics,
            padding: [4.0, 4.0],
            rows: Vec::new(),
            clear: Rgb::default(),
            last_cursor: None,
            cursor_hollow: false,
            bg_count: 0,
            glyph_count: 0,
        };
        r.write_globals(1, 1);
        r
    }

    fn instance_buffer(device: &wgpu::Device, label: &str, bytes: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes.max(256),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn cell_metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// Draw the cursor as an outline (window unfocused) instead of an inverted block.
    /// Applied on the next `prepare`, which always rebuilds the cursor row.
    pub fn set_cursor_hollow(&mut self, hollow: bool) {
        self.cursor_hollow = hollow;
    }

    pub fn padding(&self) -> [f32; 2] {
        self.padding
    }

    /// Grid size (columns, rows) that fits a surface of `width`×`height` pixels.
    pub fn grid_size_for(&self, width: u32, height: u32) -> (u16, u16) {
        let usable = |px: u32, pad: f32, cell: u32| {
            (((px as f32 - 2.0 * pad).max(0.0) / cell as f32) as u32).clamp(1, u16::MAX as u32)
                as u16
        };
        (
            usable(width, self.padding[0], self.metrics.width),
            usable(height, self.padding[1], self.metrics.height),
        )
    }

    fn write_globals(&self, width: u32, height: u32) {
        let g = Globals {
            viewport: [width.max(1) as f32, height.max(1) as f32],
            cell: [self.metrics.width as f32, self.metrics.height as f32],
            padding: self.padding,
            atlas_size: ATLAS_SIZE as f32,
            _pad: 0.0,
        };
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
    }

    /// Bring cached instances up to date with `grid`. Only rows in `damage` (plus the rows the
    /// cursor left and entered) are rebuilt.
    pub fn prepare(&mut self, grid: &GridSnapshot, damage: &Damage) {
        let full =
            damage.full || self.rows.len() != grid.rows.len() || self.clear != grid.default_bg;
        self.clear = grid.default_bg;
        self.rows
            .resize_with(grid.rows.len(), RowInstances::default);

        let cursor = grid
            .cursor
            .visible
            .then_some((grid.cursor.x, grid.cursor.y));
        let mut todo: Vec<u16> = if full {
            (0..grid.rows.len() as u16).collect()
        } else {
            damage.rows.clone()
        };
        for (_, y) in [self.last_cursor, cursor].into_iter().flatten() {
            if !todo.contains(&y) {
                todo.push(y);
            }
        }
        self.last_cursor = cursor;

        for &y in &todo {
            if !self.build_row(grid, y, cursor) {
                // Atlas full: start over with an empty atlas and rebuild every row once.
                self.atlas.reset();
                for y in 0..grid.rows.len() as u16 {
                    self.build_row(grid, y, cursor);
                }
                break;
            }
        }
    }

    /// Rebuild the instances of row `y`. Returns `false` if the atlas ran out of space.
    fn build_row(&mut self, grid: &GridSnapshot, y: u16, cursor: Option<(u16, u16)>) -> bool {
        let Some(row) = grid.rows.get(y as usize) else {
            return true;
        };
        let mut out = std::mem::take(&mut self.rows[y as usize]);
        out.bg.clear();
        out.glyphs.clear();
        let m = self.metrics;
        let underline_h = (m.height as f32 / 16.0).max(1.0) / m.height as f32;

        for (x, cell) in row.cells.iter().enumerate() {
            if cell.width == Width::Spacer {
                continue;
            }
            let (col, rowf) = (x as f32, y as f32);
            let span = if cell.width == Width::Wide { 2.0 } else { 1.0 };
            let (mut fg, mut bg) = (cell.fg, cell.bg);
            let at_cursor = cursor == Some((x as u16, y));
            let invert_cursor = at_cursor && !self.cursor_hollow;
            if cell.flags.has(CellFlags::INVERSE)
                ^ cell.flags.has(CellFlags::SELECTED)
                ^ invert_cursor
            {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.has(CellFlags::FAINT) {
                fg = dim(fg);
            }
            if bg != grid.default_bg || invert_cursor {
                out.bg.push(BgInstance {
                    cell: [col, rowf],
                    span: [span, 1.0],
                    color: rgba(bg),
                });
            }
            if at_cursor && self.cursor_hollow {
                // Four thin edges in the text colour.
                let tw = 1.0 / m.width as f32;
                let th = 1.0 / m.height as f32;
                for (c, s) in [
                    ([col, rowf], [span, th]),
                    ([col, rowf + 1.0 - th], [span, th]),
                    ([col, rowf], [tw, 1.0]),
                    ([col + span - tw, rowf], [tw, 1.0]),
                ] {
                    out.bg.push(BgInstance {
                        cell: c,
                        span: s,
                        color: rgba(grid.default_fg),
                    });
                }
            }
            if cell.flags.has(CellFlags::INVISIBLE) {
                continue;
            }
            if cell.flags.has(CellFlags::UNDERLINE) {
                out.bg.push(BgInstance {
                    cell: [col, rowf + 1.0 - 2.0 * underline_h],
                    span: [span, underline_h],
                    color: rgba(fg),
                });
            }
            if cell.flags.has(CellFlags::STRIKETHROUGH) {
                out.bg.push(BgInstance {
                    cell: [col, rowf + 0.5],
                    span: [span, underline_h],
                    color: rgba(fg),
                });
            }

            // Combining marks beyond the base codepoint are not drawn yet (gap, cycle 001).
            let Some(&cp) = row.text_of(cell).first() else {
                continue;
            };
            let Some(ch) = char::from_u32(cp) else {
                continue;
            };
            if ch == ' ' {
                continue;
            }
            let key = if boxdraw::is_procedural(ch) {
                AtlasKey::Procedural(ch)
            } else {
                AtlasKey::Glyph(GlyphKey {
                    ch,
                    bold: cell.flags.has(CellFlags::BOLD),
                    italic: cell.flags.has(CellFlags::ITALIC),
                })
            };
            let entry = match self.atlas.get(&key) {
                Some(e) => e,
                None => match self.load_glyph(key) {
                    Ok(e) => e,
                    Err(()) => {
                        self.rows[y as usize] = out;
                        return false;
                    }
                },
            };
            if let Some(e) = entry {
                out.glyphs.push(GlyphInstance {
                    cell: [col, rowf],
                    offset: [e.left as f32, m.baseline as f32 - e.top as f32],
                    size: [e.width as f32, e.height as f32],
                    uv_origin: [e.x as f32, e.y as f32],
                    color: rgba(fg),
                });
            }
        }
        self.rows[y as usize] = out;
        true
    }

    /// Rasterize and upload one glyph. `Err` = atlas full.
    fn load_glyph(&mut self, key: AtlasKey) -> Result<Option<AtlasEntry>, ()> {
        let bitmap = match key {
            AtlasKey::Procedural(ch) => boxdraw::draw(ch, self.metrics),
            AtlasKey::Glyph(g) => self.raster.rasterize(g),
        };
        let Some(b) = bitmap.filter(|b| b.width > 0 && b.height > 0) else {
            self.atlas.insert_empty(key);
            return Ok(None);
        };
        let e = self
            .atlas
            .allocate(key, b.width, b.height, b.left, b.top)
            .ok_or(())?;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: e.x,
                    y: e.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &b.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(b.width),
                rows_per_image: Some(b.height),
            },
            wgpu::Extent3d {
                width: b.width,
                height: b.height,
                depth_or_array_layers: 1,
            },
        );
        Ok(Some(e))
    }

    /// Encode the prepared grid into `view` (`width`×`height` pixels) and submit it.
    pub fn render(&mut self, view: &wgpu::TextureView, width: u32, height: u32) -> FrameStats {
        let started = Instant::now();
        self.write_globals(width, height);

        let bg: Vec<BgInstance> = self
            .rows
            .iter()
            .flat_map(|r| r.bg.iter().copied())
            .collect();
        let glyphs: Vec<GlyphInstance> = self
            .rows
            .iter()
            .flat_map(|r| r.glyphs.iter().copied())
            .collect();
        Self::upload(
            &self.device,
            &self.queue,
            &mut self.bg_buffer,
            "bg instances",
            &bg,
        );
        Self::upload(
            &self.device,
            &self.queue,
            &mut self.glyph_buffer,
            "glyph instances",
            &glyphs,
        );
        self.bg_count = bg.len() as u32;
        self.glyph_count = glyphs.len() as u32;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let c = rgba(self.clear);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("grid"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: c[0] as f64,
                            g: c[1] as f64,
                            b: c[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            if self.bg_count > 0 {
                pass.set_pipeline(&self.bg_pipeline);
                pass.set_vertex_buffer(0, self.bg_buffer.slice(..));
                pass.draw(0..6, 0..self.bg_count);
            }
            if self.glyph_count > 0 {
                pass.set_pipeline(&self.glyph_pipeline);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, 0..self.glyph_count);
            }
        }
        self.queue.submit([encoder.finish()]);
        FrameStats {
            cpu_ms: started.elapsed().as_secs_f32() * 1000.0,
            bg_instances: self.bg_count,
            glyph_instances: self.glyph_count,
        }
    }

    fn upload<T: Pod>(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        buffer: &mut wgpu::Buffer,
        label: &str,
        data: &[T],
    ) {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        if bytes.is_empty() {
            return;
        }
        if bytes.len() as u64 > buffer.size() {
            *buffer =
                Self::instance_buffer(device, label, (bytes.len() as u64).next_power_of_two());
        }
        queue.write_buffer(buffer, 0, bytes);
    }
}

#[cfg(test)]
mod tests;
