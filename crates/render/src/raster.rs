//! Glyph rasterization (`contracts/render.md`). Cycle 001 ships one implementation, `swash`,
//! behind the trait (plan: native rasterizers are deferred, YAGNI).
use std::collections::HashMap;

use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Format, Transform};
use swash::{FontRef, Weight};

/// Pixel geometry of one terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellMetrics {
    pub width: u32,
    pub height: u32,
    /// Distance from the cell top to the text baseline.
    pub baseline: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub ch: char,
    pub bold: bool,
    pub italic: bool,
}

/// 8-bit coverage bitmap. `left`/`top` place it relative to the pen position on the baseline
/// (`top` is positive upwards, as in FreeType).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GlyphBitmap {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
}

pub trait GlyphRasterizer {
    fn metrics(&self) -> CellMetrics;
    /// `None` when no available font has the character (the cell is drawn empty).
    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap>;
}

#[derive(Debug)]
pub enum FontError {
    NotFound(String),
    Unreadable(String),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::NotFound(s) => write!(f, "font not found: {s}"),
            FontError::Unreadable(s) => write!(f, "font unreadable: {s}"),
        }
    }
}
impl std::error::Error for FontError {}

/// Owned font bytes + face index (swash borrows from it per call).
struct Face {
    data: Vec<u8>,
    index: usize,
    /// Real bold/italic face (no synthesis needed for that attribute).
    bold: bool,
    italic: bool,
}

impl Face {
    fn font(&self) -> FontRef<'_> {
        FontRef::from_index(&self.data, self.index).expect("validated at load")
    }
}

/// Monospace families tried, in order, when the configured one is not installed.
pub(crate) const MONOSPACE_FAMILIES: &[&str] = &[
    "Cascadia Mono",
    "Consolas",
    "Menlo",
    "SF Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Ubuntu Mono",
    "Courier New",
];

/// Families tried, in order, for characters the primary font lacks.
const FALLBACK_FAMILIES: &[&str] = &[
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "MS Gothic",
    "Apple Symbols",
    "Apple Color Emoji",
    "Hiragino Sans",
    "DejaVu Sans",
    "Noto Sans CJK JP",
    "Noto Color Emoji",
];

pub struct SwashRasterizer {
    /// [regular, bold, italic, bold-italic]; missing styles fall back to regular + synthesis.
    styles: [Option<Face>; 4],
    fallbacks: Vec<Face>,
    size_px: f32,
    metrics: CellMetrics,
    /// The requested family when it was not installed and the system monospace was used.
    missing_family: Option<String>,
    ctx: ScaleContext,
    cache_misses: HashMap<GlyphKey, ()>,
}

impl SwashRasterizer {
    /// Load `family` from the system fonts at `size_pt` points and `scale` (DPI factor).
    /// Falls back to the system monospace family when `family` is not installed.
    pub fn from_system(family: &str, size_pt: f32, scale: f32) -> Result<Self, FontError> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self::from_db(&db, family, size_pt, scale)
    }

    pub fn from_db(
        db: &fontdb::Database,
        family: &str,
        size_pt: f32,
        scale: f32,
    ) -> Result<Self, FontError> {
        let load = |fam: fontdb::Family<'_>, weight: fontdb::Weight, style: fontdb::Style| {
            let id = db.query(&fontdb::Query {
                families: &[fam],
                weight,
                style,
                ..Default::default()
            })?;
            let info = db.face(id)?;
            let (bold, italic) = (info.weight.0 >= 600, info.style != fontdb::Style::Normal);
            db.with_face_data(id, |data, index| {
                FontRef::from_index(data, index as usize).map(|_| Face {
                    data: data.to_vec(),
                    index: index as usize,
                    bold,
                    italic,
                })
            })
            .flatten()
        };
        let combos = [
            (fontdb::Weight::NORMAL, fontdb::Style::Normal),
            (fontdb::Weight::BOLD, fontdb::Style::Normal),
            (fontdb::Weight::NORMAL, fontdb::Style::Italic),
            (fontdb::Weight::BOLD, fontdb::Style::Italic),
        ];
        // The requested family, else a well-known monospace one, else any monospaced face.
        // (fontdb's generic `Family::Monospace` means "Courier New", absent on most Linux.)
        let installed =
            |name: &str| load(fontdb::Family::Name(name), combos[0].0, combos[0].1).is_some();
        let generic = family.eq_ignore_ascii_case("monospace");
        let chosen: Option<String> = if !generic && installed(family) {
            Some(family.to_string())
        } else {
            MONOSPACE_FAMILIES
                .iter()
                .find(|f| installed(f))
                .map(|f| f.to_string())
                .or_else(|| {
                    db.faces()
                        .filter(|f| f.monospaced)
                        .find_map(|f| f.families.first().map(|(n, _)| n.clone()))
                })
        };
        let Some(chosen) = chosen else {
            return Err(FontError::NotFound(family.to_string()));
        };
        let missing = (!generic && chosen != family).then(|| family.to_string());
        let fam = fontdb::Family::Name(&chosen);
        let styles = combos.map(|(w, s)| load(fam, w, s));
        if styles[0].is_none() {
            return Err(FontError::NotFound(family.to_string()));
        }
        let fallbacks = FALLBACK_FAMILIES
            .iter()
            .filter_map(|f| {
                load(
                    fontdb::Family::Name(f),
                    fontdb::Weight::NORMAL,
                    fontdb::Style::Normal,
                )
            })
            .collect();
        let mut r = Self::from_faces(styles, fallbacks, size_pt * scale * 96.0 / 72.0);
        r.missing_family = missing;
        Ok(r)
    }

    /// From raw font bytes (tests, bundled fonts). Uses face 0 for every style.
    pub fn from_bytes(data: Vec<u8>, size_px: f32) -> Result<Self, FontError> {
        FontRef::from_index(&data, 0).ok_or(FontError::Unreadable("invalid font data".into()))?;
        let face = Face {
            data,
            index: 0,
            bold: false,
            italic: false,
        };
        Ok(Self::from_faces(
            [Some(face), None, None, None],
            Vec::new(),
            size_px,
        ))
    }

    fn from_faces(styles: [Option<Face>; 4], fallbacks: Vec<Face>, size_px: f32) -> Self {
        let regular = styles[0].as_ref().expect("regular face").font();
        let m = regular.metrics(&[]).scale(size_px);
        let gm = regular.glyph_metrics(&[]).scale(size_px);
        let advance = gm.advance_width(regular.charmap().map('M'));
        let metrics = CellMetrics {
            width: advance.ceil().max(1.0) as u32,
            height: (m.ascent + m.descent + m.leading).ceil().max(1.0) as u32,
            baseline: (m.ascent + m.leading / 2.0).ceil() as u32,
        };
        SwashRasterizer {
            styles,
            fallbacks,
            size_px,
            metrics,
            missing_family: None,
            ctx: ScaleContext::new(),
            cache_misses: HashMap::new(),
        }
    }

    /// `Some(family)` when that family was not installed and the system monospace was used
    /// instead; the app shows it on the notice line (FR8: never fall back silently).
    pub fn missing_family(&self) -> Option<&str> {
        self.missing_family.as_deref()
    }

    pub fn size_px(&self) -> f32 {
        self.size_px
    }
}

impl GlyphRasterizer for SwashRasterizer {
    fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap> {
        if self.cache_misses.contains_key(&key) {
            return None;
        }
        let slot = key.bold as usize | (key.italic as usize) << 1;
        let styled = self.styles[slot].as_ref().or(self.styles[0].as_ref())?;
        // Pick the first face that has the character: styled, then fallbacks.
        let face = std::iter::once(styled)
            .chain(self.fallbacks.iter())
            .find(|f| f.font().charmap().map(key.ch) != 0);
        let Some(face) = face else {
            self.cache_misses.insert(key, ());
            return None;
        };
        let font = face.font();
        let glyph = font.charmap().map(key.ch);
        let mut scaler = self.ctx.builder(font).size(self.size_px).hint(true).build();
        let mut render = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ]);
        render.format(Format::Alpha);
        if key.bold && !face.bold && font.attributes().weight() < Weight::SEMI_BOLD {
            render.embolden(self.size_px / 24.0);
        }
        if key.italic && !face.italic {
            render.transform(Some(Transform::skew(
                swash::zeno::Angle::from_degrees(12.0),
                swash::zeno::Angle::ZERO,
            )));
        }
        let image = render.render(&mut scaler, glyph)?;
        Some(GlyphBitmap {
            width: image.placement.width,
            height: image.placement.height,
            left: image.placement.left,
            top: image.placement.top,
            data: image.data,
        })
    }
}
