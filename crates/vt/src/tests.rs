//! Contract tests for `contracts/vt.md`. The fallback core (`vte`) must pass the same set.
use super::*;

fn term() -> Terminal {
    Terminal::new(20, 5, 100).expect("terminal")
}

fn line(t: &mut Terminal, y: usize) -> String {
    t.screen_text().lines().nth(y).unwrap_or("").to_string()
}

#[test]
fn feed_then_snapshot_reflects_every_byte() {
    let mut t = term();
    t.feed(b"hello\r\nworld");
    assert_eq!(line(&mut t, 0), "hello");
    assert_eq!(line(&mut t, 1), "world");
}

#[test]
fn first_snapshot_is_full_then_only_changed_rows() {
    let mut t = term();
    let mut grid = GridSnapshot::default();
    let d = t.snapshot(&mut grid).unwrap();
    assert!(d.full, "first snapshot must be full");
    assert_eq!(grid.rows.len(), 5);

    let d = t.snapshot(&mut grid).unwrap();
    assert!(d.is_empty(), "nothing changed, got {d:?}");

    t.feed(b"\x1b[3;1Hx"); // writes on row index 2; the cursor leaves row 0
    let d = t.snapshot(&mut grid).unwrap();
    assert!(!d.full);
    // Row 2 changed; row 0 is redrawn because the cursor left it. Untouched rows are not.
    assert!(d.rows.contains(&2), "changed row missing: {d:?}");
    for untouched in [1, 3, 4] {
        assert!(
            !d.rows.contains(&untouched),
            "row {untouched} was not touched: {d:?}"
        );
    }
}

#[test]
fn resize_reports_full_damage() {
    let mut t = term();
    let mut grid = GridSnapshot::default();
    t.snapshot(&mut grid).unwrap();
    t.resize(30, 8, (8, 16)).unwrap();
    let d = t.snapshot(&mut grid).unwrap();
    assert!(d.full);
    assert_eq!((grid.cols, grid.rows.len()), (30, 8));
}

#[test]
fn truecolor_and_bold_reach_the_cell() {
    let mut t = term();
    t.feed(b"\x1b[1;38;2;10;20;30mA");
    let mut grid = GridSnapshot::default();
    t.snapshot(&mut grid).unwrap();
    let cell = grid.rows[0].cells[0];
    assert_eq!(
        cell.fg,
        Rgb {
            r: 10,
            g: 20,
            b: 30
        }
    );
    assert!(cell.flags.has(CellFlags::BOLD));
}

#[test]
fn wide_char_takes_two_cells() {
    let mut t = term();
    t.feed("日x".as_bytes());
    let mut grid = GridSnapshot::default();
    t.snapshot(&mut grid).unwrap();
    let row = &grid.rows[0];
    assert_eq!(row.cells[0].width, Width::Wide);
    assert_eq!(row.cells[1].width, Width::Spacer);
    assert_eq!(row.text_of(&row.cells[2]), &['x' as u32]);
}

#[test]
fn grapheme_cluster_stays_in_one_cell() {
    let mut t = term();
    t.feed("e\u{301}".as_bytes()); // e + combining acute accent
    let mut grid = GridSnapshot::default();
    t.snapshot(&mut grid).unwrap();
    let row = &grid.rows[0];
    assert_eq!(row.text_of(&row.cells[0]), &['e' as u32, 0x301]);
}

#[test]
fn device_attributes_query_produces_a_reply() {
    let mut t = term();
    t.feed(b"\x1b[c"); // DA1
    let reply = t.take_replies();
    assert!(reply.starts_with(b"\x1b[?"), "unexpected reply {reply:?}");
    assert!(t.take_replies().is_empty(), "replies are drained");
}

#[test]
fn arrow_key_follows_cursor_key_mode() {
    let mut t = term();
    let ev = KeyEvent {
        key: Key::ARROW_UP,
        action: KeyAction::Press,
        mods: Mods::default(),
        text: None,
        unshifted: 0,
    };
    let mut out = Vec::new();
    t.encode_key(&ev, &mut out).unwrap();
    assert_eq!(out, b"\x1b[A");

    t.feed(b"\x1b[?1h"); // DECCKM: application cursor keys
    out.clear();
    t.encode_key(&ev, &mut out).unwrap();
    assert_eq!(out, b"\x1bOA");
}

#[test]
fn ctrl_c_encodes_etx() {
    let mut t = term();
    let ev = KeyEvent {
        key: Key::letter('c').unwrap(),
        action: KeyAction::Press,
        mods: Mods {
            ctrl: true,
            ..Default::default()
        },
        text: None,
        unshifted: 'c' as u32,
    };
    let mut out = Vec::new();
    t.encode_key(&ev, &mut out).unwrap();
    assert_eq!(out, [0x03]);
}

#[test]
fn bracketed_paste_mode_is_reported() {
    let mut t = term();
    assert!(!t.bracketed_paste());
    t.feed(b"\x1b[?2004h");
    assert!(t.bracketed_paste());
}

#[test]
fn scrollback_keeps_lines_and_viewport_scrolls() {
    let mut t = term();
    for i in 0..10 {
        t.feed(format!("line{i}\r\n").as_bytes());
    }
    t.scroll_viewport(-3).unwrap();
    assert_eq!(line(&mut t, 0), "line3");
    t.scroll_to_bottom().unwrap();
    assert_eq!(line(&mut t, 0), "line6");
}

#[test]
fn default_colors_reach_the_snapshot() {
    let mut t = term();
    let fg = Rgb { r: 1, g: 2, b: 3 };
    let bg = Rgb {
        r: 250,
        g: 251,
        b: 252,
    };
    t.set_default_colors(fg, bg).unwrap();
    let mut g = GridSnapshot::default();
    let d = t.snapshot(&mut g).unwrap();
    assert!(d.full, "a scheme change repaints everything");
    assert_eq!((g.default_fg, g.default_bg), (fg, bg));
}

#[test]
fn osc_title_is_readable() {
    let mut t = term();
    assert_eq!(t.title(), "");
    t.feed(b"\x1b]2;hello title\x07");
    assert_eq!(t.title(), "hello title");
}

#[test]
fn deep_scrollback_follows_the_line_limit_not_a_byte_cap() {
    // 20,000 full-width lines are megabytes of history: far beyond the library's default
    // 10,000-byte cap, well inside a 50,000-line setting.
    let mut t = Terminal::new(80, 5, 50_000).unwrap();
    let pad = "x".repeat(70);
    for i in 0..20_000 {
        t.feed(format!("L{i:05}{pad}\r\n").as_bytes());
    }
    t.scroll_viewport(-19_000).unwrap();
    let top = line(&mut t, 0);
    assert!(top.starts_with("L00996"), "scrolled 19,000 up, saw {top:?}");
}

#[test]
fn invalidate_makes_the_next_snapshot_full() {
    let mut t = term();
    t.feed(b"abc");
    let mut g = GridSnapshot::default();
    t.snapshot(&mut g).unwrap();
    assert!(t.snapshot(&mut g).unwrap().is_empty(), "nothing changed");
    t.invalidate();
    let d = t.snapshot(&mut g).unwrap();
    assert!(
        d.full,
        "invalidate must force a full snapshot (notice dismissal relies on it)"
    );
}
