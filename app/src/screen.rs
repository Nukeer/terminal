//! What the app paints over the emulator's grid: the selection (FR7) and the notice line
//! (`ux-design.md`). Both work on the render-owned `GridSnapshot`, after `snapshot`.
use term_vt::{Cell, CellFlags, GridSnapshot, Rgb, Width};

/// A cell position in the visible viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub row: u16,
    pub col: u16,
}

/// A contiguous selection in viewport coordinates, from where the drag started (`anchor`) to
/// where the pointer is (`head`). Kept in viewport space for this cycle: scrolling clears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub head: Point,
}

impl Selection {
    pub fn ordered(&self) -> (Point, Point) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        let (s, e) = self.ordered();
        Point { row, col } >= s && Point { row, col } <= e
    }

    pub fn rows(&self) -> std::ops::RangeInclusive<u16> {
        let (s, e) = self.ordered();
        s.row..=e.row
    }
}

/// Set or clear the selected flag on every cell of `rows`.
pub fn apply_selection(grid: &mut GridSnapshot, sel: Option<&Selection>, rows: &[u16]) {
    for &y in rows {
        let Some(row) = grid.rows.get_mut(y as usize) else {
            continue;
        };
        for (x, cell) in row.cells.iter_mut().enumerate() {
            let on = sel.is_some_and(|s| s.contains(x as u16, y));
            if on {
                cell.flags.0 |= CellFlags::SELECTED;
            } else {
                cell.flags.0 &= !CellFlags::SELECTED;
            }
        }
    }
}

/// Text under the selection: one line per row, trailing blanks trimmed, joined by `\n`.
pub fn selection_text(grid: &GridSnapshot, sel: &Selection) -> String {
    let (s, e) = sel.ordered();
    let mut lines = Vec::new();
    for y in s.row..=e.row {
        let Some(row) = grid.rows.get(y as usize) else {
            break;
        };
        let from = if y == s.row { s.col as usize } else { 0 };
        let to = if y == e.row {
            (e.col as usize + 1).min(row.cells.len())
        } else {
            row.cells.len()
        };
        let mut line = String::new();
        for cell in row.cells.get(from..to).unwrap_or_default() {
            if cell.width == Width::Spacer {
                continue;
            }
            let cps = row.text_of(cell);
            if cps.is_empty() {
                line.push(' ');
            } else {
                line.extend(cps.iter().filter_map(|&c| char::from_u32(c)));
            }
        }
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}

/// Warning colours of the notice line (amber on near-black: contrast ratio above 7:1).
pub const NOTICE_FG: Rgb = Rgb {
    r: 0x1d,
    g: 0x1f,
    b: 0x21,
};
pub const NOTICE_BG: Rgb = Rgb {
    r: 0xf0,
    g: 0xc6,
    b: 0x74,
};

/// One notice from config warnings, the action first and the file last, so a long path
/// cannot push the fix off the single row: `config.toml line 4: size …` becomes
/// `size … — config.toml line 4`.
pub fn notice_text(warnings: &[String]) -> String {
    const FILE: &str = "config.toml";
    let one = |w: &String| -> String {
        let Some(i) = w.find(FILE) else {
            return w.clone();
        };
        let (loc, after) = w.split_at(i + FILE.len());
        if let Some(msg) = after.strip_prefix(": ") {
            return format!("{msg} — {loc}");
        }
        if let Some(rest) = after.strip_prefix(" line ")
            && let Some((n, msg)) = rest.split_once(": ")
        {
            return format!("{msg} — {loc} line {n}");
        }
        w.clone()
    };
    warnings.iter().map(one).collect::<Vec<_>>().join(" · ")
}

/// Paint `text` over row 0 (truncated to the width; the rest of the row in notice colours).
pub fn overlay_notice(grid: &mut GridSnapshot, text: &str) {
    let Some(row) = grid.rows.first_mut() else {
        return;
    };
    let cols = row.cells.len();
    row.codepoints.clear();
    row.cells.clear();
    let mut chars = text.chars().filter(|c| !c.is_control());
    for _ in 0..cols {
        let ch = chars.next();
        let start = row.codepoints.len() as u32;
        if let Some(c) = ch {
            row.codepoints.push(c as u32);
        }
        row.cells.push(Cell {
            cp_start: start,
            cp_len: ch.is_some() as u16,
            width: Width::Narrow,
            fg: NOTICE_FG,
            bg: NOTICE_BG,
            flags: CellFlags::default(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use term_vt::Terminal;

    fn grid(text: &[u8]) -> GridSnapshot {
        let mut t = Terminal::new(10, 3, 0).unwrap();
        t.feed(text);
        let mut g = GridSnapshot::default();
        t.snapshot(&mut g).unwrap();
        g
    }

    fn p(col: u16, row: u16) -> Point {
        Point { row, col }
    }

    #[test]
    fn backwards_drag_selects_the_same_range() {
        let a = Selection {
            anchor: p(3, 0),
            head: p(1, 1),
        };
        assert_eq!(a.ordered(), (p(3, 0), p(1, 1)));
        assert!(a.contains(9, 0) && a.contains(0, 1) && a.contains(1, 1));
        assert!(!a.contains(2, 0) && !a.contains(2, 1));
    }

    #[test]
    fn text_spans_rows_and_trims_trailing_blanks() {
        let g = grid(b"hello\r\nworld");
        let s = Selection {
            anchor: p(1, 0),
            head: p(2, 1),
        };
        assert_eq!(selection_text(&g, &s), "ello\nwor");
    }

    #[test]
    fn wide_characters_are_copied_once() {
        let g = grid("a\u{4e2d}b".as_bytes());
        let s = Selection {
            anchor: p(0, 0),
            head: p(9, 0),
        };
        assert_eq!(selection_text(&g, &s), "a\u{4e2d}b");
    }

    #[test]
    fn apply_sets_and_clears_the_flag() {
        let mut g = grid(b"abc");
        let s = Selection {
            anchor: p(1, 0),
            head: p(1, 0),
        };
        apply_selection(&mut g, Some(&s), &[0]);
        let sel = |g: &GridSnapshot, x: usize| g.rows[0].cells[x].flags.has(CellFlags::SELECTED);
        assert!(!sel(&g, 0) && sel(&g, 1) && !sel(&g, 2));
        apply_selection(&mut g, None, &[0]);
        assert!(!sel(&g, 1));
    }

    #[test]
    fn notice_puts_the_fix_before_the_path() {
        let w = |s: &str| vec![s.to_string()];
        assert_eq!(
            notice_text(&w(
                "C:/very/long/config.toml: font.size 200 out of range 6–72, using 13"
            )),
            "font.size 200 out of range 6–72, using 13 — C:/very/long/config.toml"
        );
        assert_eq!(
            notice_text(&w("/home/u/config.toml line 4: expected `=`")),
            "expected `=` — /home/u/config.toml line 4"
        );
        assert_eq!(notice_text(&w("something else")), "something else");
    }

    #[test]
    fn notice_covers_row_zero_only() {
        let mut g = grid(b"xx\r\nyy");
        overlay_notice(&mut g, "config.toml line 4: bad");
        let row = &g.rows[0];
        assert_eq!(row.cells.len(), 10);
        assert_eq!(row.text_of(&row.cells[0]), &['c' as u32]);
        assert!(row.cells.iter().all(|c| c.bg == NOTICE_BG));
        assert_eq!(g.rows[1].text_of(&g.rows[1].cells[0]), &['y' as u32]);
    }
}
