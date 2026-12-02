//! Box-drawing (U+2500–U+257F) and block elements (U+2580–U+259F) drawn by code so they
//! join pixel-exactly across cells, whatever the font (`contracts/render.md`, FR5).
use crate::raster::{CellMetrics, GlyphBitmap};

/// Line weight of one arm of a box-drawing character.
#[derive(Clone, Copy, PartialEq, Eq)]
enum W {
    None,
    Light,
    Heavy,
    Double,
}
use W::{Double as D, Heavy as H, Light as L, None as N};

/// (up, down, left, right) arms for the box-drawing characters we draw procedurally.
fn arms(ch: char) -> Option<[W; 4]> {
    Some(match ch {
        '─' => [N, N, L, L],
        '━' => [N, N, H, H],
        '│' => [L, L, N, N],
        '┃' => [H, H, N, N],
        '┌' => [N, L, N, L],
        '┏' => [N, H, N, H],
        '┐' => [N, L, L, N],
        '┓' => [N, H, H, N],
        '└' => [L, N, N, L],
        '┗' => [H, N, N, H],
        '┘' => [L, N, L, N],
        '┛' => [H, N, H, N],
        '├' => [L, L, N, L],
        '┣' => [H, H, N, H],
        '┤' => [L, L, L, N],
        '┫' => [H, H, H, N],
        '┬' => [N, L, L, L],
        '┳' => [N, H, H, H],
        '┴' => [L, N, L, L],
        '┻' => [H, N, H, H],
        '┼' => [L, L, L, L],
        '╋' => [H, H, H, H],
        '╴' => [N, N, L, N],
        '╵' => [L, N, N, N],
        '╶' => [N, N, N, L],
        '╷' => [N, L, N, N],
        '═' => [N, N, D, D],
        '║' => [D, D, N, N],
        '╔' => [N, D, N, D],
        '╗' => [N, D, D, N],
        '╚' => [D, N, N, D],
        '╝' => [D, N, D, N],
        '╠' => [D, D, N, D],
        '╣' => [D, D, D, N],
        '╦' => [N, D, D, D],
        '╩' => [D, N, D, D],
        '╬' => [D, D, D, D],
        _ => return None,
    })
}

/// True when `ch` is drawn by this module instead of the font.
pub fn is_procedural(ch: char) -> bool {
    arms(ch).is_some() || ('\u{2580}'..='\u{259F}').contains(&ch)
}

/// Full-cell coverage bitmap positioned so that it fills the cell exactly
/// (`left = 0`, `top = baseline`).
pub fn draw(ch: char, m: CellMetrics) -> Option<GlyphBitmap> {
    let (w, h) = (m.width as usize, m.height as usize);
    let mut px = vec![0u8; w * h];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, v: u8| {
        for y in y0.min(h)..y1.min(h) {
            for x in x0.min(w)..x1.min(w) {
                px[y * w + x] = v;
            }
        }
    };
    if let Some([up, down, left, right]) = arms(ch) {
        let light = (h / 16).max(1);
        let heavy = (light * 2).max(2);
        let thick = |a: W| match a {
            W::Heavy => heavy,
            _ => light,
        };
        let (cx, cy) = (w / 2, h / 2);
        // Double lines: two light strokes `gap` apart around the centre line.
        let gap = light.max(2);
        let vert =
            |fill: &mut dyn FnMut(usize, usize, usize, usize, u8), a: W, y0: usize, y1: usize| {
                match a {
                    W::None => {}
                    W::Double => {
                        fill(
                            cx.saturating_sub(gap + light),
                            y0,
                            cx.saturating_sub(gap),
                            y1,
                            255,
                        );
                        fill(cx + gap, y0, cx + gap + light, y1, 255);
                    }
                    _ => {
                        let t = thick(a);
                        fill(cx - t / 2, y0, cx - t / 2 + t, y1, 255);
                    }
                }
            };
        let horz =
            |fill: &mut dyn FnMut(usize, usize, usize, usize, u8), a: W, x0: usize, x1: usize| {
                match a {
                    W::None => {}
                    W::Double => {
                        fill(
                            x0,
                            cy.saturating_sub(gap + light),
                            x1,
                            cy.saturating_sub(gap),
                            255,
                        );
                        fill(x0, cy + gap, x1, cy + gap + light, 255);
                    }
                    _ => {
                        let t = thick(a);
                        fill(x0, cy - t / 2, x1, cy - t / 2 + t, 255);
                    }
                }
            };
        // Arms overlap the centre by half a stroke so corners close without gaps.
        let over = heavy + gap;
        vert(&mut fill, up, 0, cy + over / 2);
        vert(&mut fill, down, cy.saturating_sub(over / 2), h);
        horz(&mut fill, left, 0, cx + over / 2);
        horz(&mut fill, right, cx.saturating_sub(over / 2), w);
    } else {
        let eighth_h = |n: usize| (h * n).div_ceil(8);
        let eighth_w = |n: usize| (w * n).div_ceil(8);
        match ch {
            '▀' => fill(0, 0, w, h / 2, 255),
            '\u{2581}'..='\u{2588}' => {
                // Lower one-eighth .. full block.
                let n = ch as usize - 0x2580;
                fill(0, h - eighth_h(n), w, h, 255);
            }
            '\u{2589}'..='\u{258F}' => {
                // Left seven-eighths .. left one-eighth.
                let n = 0x2590 - ch as usize;
                fill(0, 0, eighth_w(n), h, 255);
            }
            '▐' => fill(w / 2, 0, w, h, 255),
            '░' => fill(0, 0, w, h, 64),
            '▒' => fill(0, 0, w, h, 128),
            '▓' => fill(0, 0, w, h, 192),
            '▔' => fill(0, 0, w, eighth_h(1), 255),
            '▕' => fill(w - eighth_w(1), 0, w, h, 255),
            '▖' => fill(0, h / 2, w / 2, h, 255),
            '▗' => fill(w / 2, h / 2, w, h, 255),
            '▘' => fill(0, 0, w / 2, h / 2, 255),
            '▝' => fill(w / 2, 0, w, h / 2, 255),
            '▙' | '▚' | '▛' | '▜' | '▞' | '▟' => {
                let (tl, tr, bl, br) = match ch {
                    '▙' => (true, false, true, true),
                    '▚' => (true, false, false, true),
                    '▛' => (true, true, true, false),
                    '▜' => (true, true, false, true),
                    '▞' => (false, true, true, false),
                    _ => (false, true, true, true),
                };
                if tl {
                    fill(0, 0, w / 2, h / 2, 255);
                }
                if tr {
                    fill(w / 2, 0, w, h / 2, 255);
                }
                if bl {
                    fill(0, h / 2, w / 2, h, 255);
                }
                if br {
                    fill(w / 2, h / 2, w, h, 255);
                }
            }
            _ => return None,
        }
    }
    Some(GlyphBitmap {
        width: m.width,
        height: m.height,
        left: 0,
        top: m.baseline as i32,
        data: px,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: CellMetrics = CellMetrics {
        width: 10,
        height: 20,
        baseline: 15,
    };

    fn at(b: &GlyphBitmap, x: u32, y: u32) -> u8 {
        b.data[(y * b.width + x) as usize]
    }

    #[test]
    fn full_block_covers_the_cell() {
        let b = draw('█', M).unwrap();
        assert!(b.data.iter().all(|&v| v == 255));
    }

    #[test]
    fn horizontal_line_touches_both_edges_and_not_top() {
        let b = draw('─', M).unwrap();
        assert_eq!(at(&b, 0, 10), 255);
        assert_eq!(at(&b, 9, 10), 255);
        assert_eq!(at(&b, 5, 0), 0);
    }

    #[test]
    fn vertical_line_touches_top_and_bottom() {
        let b = draw('│', M).unwrap();
        assert_eq!(at(&b, 5, 0), 255);
        assert_eq!(at(&b, 5, 19), 255);
        assert_eq!(at(&b, 0, 10), 0);
    }

    #[test]
    fn corner_joins_down_and_right_only() {
        let b = draw('┌', M).unwrap();
        assert_eq!(at(&b, 9, 10), 255, "right arm reaches the edge");
        assert_eq!(at(&b, 5, 19), 255, "down arm reaches the edge");
        assert_eq!(at(&b, 0, 10), 0, "no left arm");
        assert_eq!(at(&b, 5, 0), 0, "no up arm");
    }

    #[test]
    fn lower_half_block() {
        let b = draw('▄', M).unwrap();
        assert_eq!(at(&b, 5, 2), 0);
        assert_eq!(at(&b, 5, 15), 255);
    }

    #[test]
    fn ordinary_text_is_not_procedural() {
        assert!(!is_procedural('A'));
        assert!(draw('A', M).is_none());
    }
}
