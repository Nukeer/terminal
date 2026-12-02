//! Shelf-packed glyph atlas: CPU-side bookkeeping only. The renderer uploads each new entry
//! once; afterwards a glyph costs one hash lookup per cell (research §4: keep the lookup
//! cheap — AtlasEngine's prototype spent a third of its CPU hashing glyphs).
use std::collections::HashMap;

use crate::raster::GlyphKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AtlasKey {
    Glyph(GlyphKey),
    /// Procedurally drawn box/block character (style-independent).
    Procedural(char),
}

/// Where a glyph lives in the atlas and how to place it in a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasEntry {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Offset from the cell's left edge.
    pub left: i32,
    /// Distance above the baseline of the bitmap's top row.
    pub top: i32,
}

#[derive(Debug)]
struct Shelf {
    y: u32,
    height: u32,
    next_x: u32,
}

#[derive(Debug)]
pub struct Atlas {
    size: u32,
    shelves: Vec<Shelf>,
    entries: HashMap<AtlasKey, Option<AtlasEntry>>,
}

/// One pixel of padding around each glyph avoids sampling a neighbour with linear filtering.
const PAD: u32 = 1;

impl Atlas {
    pub fn new(size: u32) -> Self {
        Atlas {
            size,
            shelves: Vec::new(),
            entries: HashMap::with_capacity(256),
        }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `Some(None)` = known to have no bitmap (blank glyph or missing in every font).
    pub fn get(&self, key: &AtlasKey) -> Option<Option<AtlasEntry>> {
        self.entries.get(key).copied()
    }

    /// Remember that `key` renders nothing.
    pub fn insert_empty(&mut self, key: AtlasKey) {
        self.entries.insert(key, None);
    }

    /// Reserve space for a `width`×`height` bitmap. `None` when the atlas is full; the caller
    /// then clears it (`reset`) and re-rasterizes what the current frame needs.
    pub fn allocate(
        &mut self,
        key: AtlasKey,
        width: u32,
        height: u32,
        left: i32,
        top: i32,
    ) -> Option<AtlasEntry> {
        let (w, h) = (width + PAD, height + PAD);
        if w > self.size || h > self.size {
            return None;
        }
        let shelf = match self
            .shelves
            .iter_mut()
            .filter(|s| s.height >= h && s.next_x + w <= self.size)
            .min_by_key(|s| s.height)
        {
            Some(s) => s,
            None => {
                let y = self.shelves.last().map_or(0, |s| s.y + s.height);
                if y + h > self.size {
                    return None;
                }
                self.shelves.push(Shelf {
                    y,
                    height: h,
                    next_x: 0,
                });
                self.shelves.last_mut().unwrap()
            }
        };
        let entry = AtlasEntry {
            x: shelf.next_x,
            y: shelf.y,
            width,
            height,
            left,
            top,
        };
        shelf.next_x += w;
        self.entries.insert(key, Some(entry));
        Some(entry)
    }

    pub fn reset(&mut self) {
        self.shelves.clear();
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char) -> AtlasKey {
        AtlasKey::Glyph(GlyphKey {
            ch: c,
            bold: false,
            italic: false,
        })
    }

    #[test]
    fn entries_do_not_overlap() {
        let mut a = Atlas::new(64);
        let mut rects = Vec::new();
        for (i, c) in "abcdefghijklmnop".chars().enumerate() {
            let e = a.allocate(key(c), 7 + (i as u32 % 3), 12, 0, 10).unwrap();
            rects.push(e);
        }
        for (i, r) in rects.iter().enumerate() {
            assert!(r.x + r.width <= 64 && r.y + r.height <= 64);
            for s in &rects[i + 1..] {
                let disjoint = r.x + r.width <= s.x
                    || s.x + s.width <= r.x
                    || r.y + r.height <= s.y
                    || s.y + s.height <= r.y;
                assert!(disjoint, "{r:?} overlaps {s:?}");
            }
        }
        assert_eq!(a.get(&key('a')), Some(Some(rects[0])));
    }

    #[test]
    fn full_atlas_refuses_then_reset_frees() {
        let mut a = Atlas::new(16);
        assert!(a.allocate(key('a'), 15, 15, 0, 0).is_some());
        assert!(a.allocate(key('b'), 15, 15, 0, 0).is_none());
        a.reset();
        assert!(a.is_empty());
        assert!(a.allocate(key('b'), 15, 15, 0, 0).is_some());
    }
}
