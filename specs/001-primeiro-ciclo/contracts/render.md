# Contract — `render`

```rust
pub trait GlyphRasterizer {
    fn metrics(&self) -> CellMetrics;                       // cell width/height, baseline
    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap>;
}

pub struct Renderer { /* wgpu device, surface, atlas, pipelines */ }
impl Renderer {
    pub fn new(window: Arc<winit::window::Window>, raster: Box<dyn GlyphRasterizer>) -> Result<Self, RenderError>;
    pub fn resize(&mut self, px_width: u32, px_height: u32);
    /// Upload only damaged rows; one instanced draw for backgrounds, one for glyphs.
    pub fn draw(&mut self, grid: &GridSnapshot, damage: &Damage) -> Result<FrameStats, RenderError>;
}
```

`FrameStats` returns CPU (Central Processing Unit) time spent and the present timestamp —
the benchmark harness reads it. Box-drawing (U+2500–U+257F) and block elements
(U+2580–U+259F) are generated procedurally, never taken from the font.
