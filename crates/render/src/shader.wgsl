// One instanced quad per cell. Pass 1 draws backgrounds, pass 2 draws glyphs from the
// R8 coverage atlas tinted with the cell's foreground colour.

struct Globals {
    viewport: vec2<f32>,   // surface size in pixels
    cell: vec2<f32>,       // cell size in pixels
    padding: vec2<f32>,    // window padding in pixels
    atlas_size: f32,
    _pad: f32,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

fn corner(i: u32) -> vec2<f32> {
    // Two triangles: (0,0) (1,0) (0,1) / (0,1) (1,0) (1,1)
    var c = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    return c[i];
}

fn to_clip(px: vec2<f32>) -> vec4<f32> {
    let ndc = px / g.viewport * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
    return vec4(ndc, 0.0, 1.0);
}

struct BgIn {
    @location(0) cell: vec2<f32>,      // column, row (may be fractional for spans)
    @location(1) span: vec2<f32>,      // width, height in cells
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_bg(@builtin(vertex_index) vi: u32, inst: BgIn) -> Out {
    let px = g.padding + (inst.cell + corner(vi) * inst.span) * g.cell;
    var o: Out;
    o.pos = to_clip(px);
    o.color = inst.color;
    o.uv = vec2(0.0);
    return o;
}

@fragment
fn fs_bg(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}

struct GlyphIn {
    @location(0) cell: vec2<f32>,      // column, row
    @location(1) offset: vec2<f32>,    // bitmap top-left relative to the cell, pixels
    @location(2) size: vec2<f32>,      // bitmap size in pixels
    @location(3) uv_origin: vec2<f32>, // atlas position in pixels
    @location(4) color: vec4<f32>,
};

@vertex
fn vs_glyph(@builtin(vertex_index) vi: u32, inst: GlyphIn) -> Out {
    let c = corner(vi);
    let px = g.padding + inst.cell * g.cell + inst.offset + c * inst.size;
    var o: Out;
    o.pos = to_clip(px);
    o.color = inst.color;
    o.uv = (inst.uv_origin + c * inst.size) / g.atlas_size;
    return o;
}

@fragment
fn fs_glyph(i: Out) -> @location(0) vec4<f32> {
    let coverage = textureSample(atlas, atlas_sampler, i.uv).r;
    return vec4(i.color.rgb, i.color.a * coverage);
}
