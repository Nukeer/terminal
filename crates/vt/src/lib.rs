//! Safe terminal-emulation core over libghostty-vt (ADR 0001, `contracts/vt.md`).
//!
//! This is the only crate allowed to touch `term-vt-sys`. Every FFI call is wrapped here,
//! every non-success code becomes a [`VtError`], and nothing panics across the boundary.
use core::ffi::c_void;
use core::ptr;
use std::fmt;

use term_vt_sys as sys;

/// Errors from the emulation core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtError {
    /// libghostty-vt returned a non-success result code.
    Ffi(i32),
}

impl fmt::Display for VtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VtError::Ffi(code) => write!(f, "libghostty-vt returned error code {code}"),
        }
    }
}
impl std::error::Error for VtError {}

fn check(code: sys::GhosttyResult) -> Result<(), VtError> {
    if code == sys::GHOSTTY_SUCCESS {
        Ok(())
    } else {
        Err(VtError::Ffi(code))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<sys::GhosttyColorRgb> for Rgb {
    fn from(c: sys::GhosttyColorRgb) -> Self {
        Rgb {
            r: c.r,
            g: c.g,
            b: c.b,
        }
    }
}

/// Per-cell attributes the renderer needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellFlags(pub u16);
impl CellFlags {
    pub const BOLD: u16 = sys::GHOSTTY_STYLE_FLAG_BOLD;
    pub const ITALIC: u16 = sys::GHOSTTY_STYLE_FLAG_ITALIC;
    pub const FAINT: u16 = sys::GHOSTTY_STYLE_FLAG_FAINT;
    pub const INVERSE: u16 = sys::GHOSTTY_STYLE_FLAG_INVERSE;
    pub const INVISIBLE: u16 = sys::GHOSTTY_STYLE_FLAG_INVISIBLE;
    pub const STRIKETHROUGH: u16 = sys::GHOSTTY_STYLE_FLAG_STRIKETHROUGH;
    /// Set when the underline style (bits 8..10) is anything but "none".
    pub const UNDERLINE: u16 = sys::GHOSTTY_STYLE_UNDERLINE_MASK;
    /// Cell is selected (rendered inverted, `ux-design.md`).
    pub const SELECTED: u16 = 1 << 12;

    pub fn has(self, bit: u16) -> bool {
        self.0 & bit != 0
    }
}

/// How many columns a cell occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Width {
    #[default]
    Narrow,
    /// First half of a double-width character.
    Wide,
    /// Second half of a wide character (or wrap spacer): draw nothing.
    Spacer,
}

/// One rendered cell. Text lives in the row's codepoint pool: `cp_start..cp_start+cp_len`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cell {
    pub cp_start: u32,
    pub cp_len: u16,
    pub width: Width,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: CellFlags,
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Codepoints of every grapheme in the row (base + combining / ZWJ parts).
    pub codepoints: Vec<u32>,
}

impl Row {
    pub fn text_of(&self, cell: &Cell) -> &[u32] {
        let s = cell.cp_start as usize;
        &self.codepoints[s..s + cell.cp_len as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cursor {
    pub visible: bool,
    pub x: u16,
    pub y: u16,
}

/// Render-owned copy of the visible grid. Only damaged rows are rewritten by `snapshot`.
#[derive(Debug, Clone, Default)]
pub struct GridSnapshot {
    pub cols: u16,
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    pub default_fg: Rgb,
    pub default_bg: Rgb,
}

/// What changed since the previous snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Damage {
    pub full: bool,
    /// Indices of rewritten rows (all of them when `full`).
    pub rows: Vec<u16>,
}

impl Damage {
    pub fn is_empty(&self) -> bool {
        !self.full && self.rows.is_empty()
    }
}

/// Physical key, W3C UI Events `code` order (matches `GhosttyKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key(pub i32);
impl Key {
    pub const BACKSPACE: Key = Key(53);
    pub const ENTER: Key = Key(58);
    pub const SPACE: Key = Key(63);
    pub const TAB: Key = Key(64);
    pub const DELETE: Key = Key(68);
    pub const END: Key = Key(69);
    pub const HOME: Key = Key(71);
    pub const INSERT: Key = Key(72);
    pub const PAGE_DOWN: Key = Key(73);
    pub const PAGE_UP: Key = Key(74);
    pub const ARROW_DOWN: Key = Key(75);
    pub const ARROW_LEFT: Key = Key(76);
    pub const ARROW_RIGHT: Key = Key(77);
    pub const ARROW_UP: Key = Key(78);
    pub const ESCAPE: Key = Key(120);
    pub const UNIDENTIFIED: Key = Key(0);

    /// Letter key `A`..`Z` from an ASCII letter.
    pub fn letter(c: char) -> Option<Key> {
        c.is_ascii_alphabetic()
            .then(|| Key(20 + (c.to_ascii_uppercase() as i32 - 'A' as i32)))
    }
    /// Digit row key `0`..`9`.
    pub fn digit(d: u8) -> Option<Key> {
        (d <= 9).then(|| Key(6 + d as i32))
    }
    /// Function key `F1`..`F25`.
    pub fn function(n: u8) -> Option<Key> {
        (1..=25).contains(&n).then(|| Key(120 + n as i32))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_: bool,
}

impl Mods {
    fn bits(self) -> u16 {
        let mut b = 0;
        if self.shift {
            b |= sys::GHOSTTY_MODS_SHIFT;
        }
        if self.ctrl {
            b |= sys::GHOSTTY_MODS_CTRL;
        }
        if self.alt {
            b |= sys::GHOSTTY_MODS_ALT;
        }
        if self.super_ {
            b |= sys::GHOSTTY_MODS_SUPER;
        }
        b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

/// A key event as the window system reports it.
#[derive(Debug, Clone)]
pub struct KeyEvent<'a> {
    pub key: Key,
    pub action: KeyAction,
    pub mods: Mods,
    /// Text the key produced after layout and modifiers (e.g. "A" for shift+a), if any.
    pub text: Option<&'a str>,
    /// Codepoint of the key without shift (e.g. 'a'), 0 if unknown.
    pub unshifted: u32,
}

/// Replies the terminal must send back to the shell (device attributes, cursor reports...).
/// Boxed so its address stays stable while libghostty-vt holds it as userdata.
#[derive(Default)]
struct PtyReplies(Vec<u8>);

unsafe extern "C" fn on_write_pty(
    _term: sys::GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    if userdata.is_null() || data.is_null() {
        return;
    }
    // SAFETY: userdata is the `Box<PtyReplies>` owned by the `Terminal` that registered it,
    // alive for the whole terminal lifetime; `data..data+len` is valid for this call.
    unsafe {
        let replies = &mut *userdata.cast::<PtyReplies>();
        replies
            .0
            .extend_from_slice(core::slice::from_raw_parts(data, len));
    }
}

/// One terminal instance (grid + scrollback + modes).
pub struct Terminal {
    term: sys::GhosttyTerminal,
    state: sys::GhosttyRenderState,
    row_iter: sys::GhosttyRenderStateRowIterator,
    row_cells: sys::GhosttyRenderStateRowCells,
    key_event: sys::GhosttyKeyEvent,
    key_encoder: sys::GhosttyKeyEncoder,
    replies: Box<PtyReplies>,
    cols: u16,
    rows: u16,
    /// Scratch buffer for grapheme codepoints.
    cp_scratch: Vec<u32>,
}

// SAFETY: libghostty-vt objects are not thread-safe but have no thread affinity; `Terminal`
// owns them exclusively and every method takes `&mut self`, so moving it to another thread
// (e.g. behind a Mutex shared by the reader and render threads) is sound.
unsafe impl Send for Terminal {}

impl Terminal {
    pub fn new(cols: u16, rows: u16, scrollback_lines: usize) -> Result<Self, VtError> {
        let mut t = Terminal {
            term: ptr::null_mut(),
            state: ptr::null_mut(),
            row_iter: ptr::null_mut(),
            row_cells: ptr::null_mut(),
            key_event: ptr::null_mut(),
            key_encoder: ptr::null_mut(),
            replies: Box::default(),
            cols,
            rows,
            cp_scratch: vec![0; 16],
        };
        // On error `t` is dropped, and Drop frees whatever was already created.
        // SAFETY: out-pointers are valid; NULL allocator selects the library default.
        unsafe {
            check(sys::ghostty_terminal_new(
                ptr::null(),
                &mut t.term,
                cols,
                rows,
            ))?;
            check(sys::ghostty_render_state_new(ptr::null(), &mut t.state))?;
            check(sys::ghostty_render_state_row_iterator_new(
                ptr::null(),
                &mut t.row_iter,
            ))?;
            check(sys::ghostty_render_state_row_cells_new(
                ptr::null(),
                &mut t.row_cells,
            ))?;
            check(sys::ghostty_key_event_new(ptr::null(), &mut t.key_event))?;
            check(sys::ghostty_key_encoder_new(
                ptr::null(),
                &mut t.key_encoder,
            ))?;

            let lines = scrollback_lines;
            check(sys::ghostty_terminal_set(
                t.term,
                sys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
                (&raw const lines).cast(),
            ))?;
            // The library also caps history at 10,000 bytes by default (about one page), which
            // would silently override the line limit. The line limit is the user's setting.
            let unlimited = usize::MAX;
            check(sys::ghostty_terminal_set(
                t.term,
                sys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                (&raw const unlimited).cast(),
            ))?;
            let userdata: *mut PtyReplies = &mut *t.replies;
            check(sys::ghostty_terminal_set(
                t.term,
                sys::GHOSTTY_TERMINAL_OPT_USERDATA,
                userdata.cast_const().cast(),
            ))?;
            let cb: sys::GhosttyTerminalWritePtyFn = Some(on_write_pty);
            check(sys::ghostty_terminal_set(
                t.term,
                sys::GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                cb.map_or(ptr::null(), |f| f as *const c_void),
            ))?;
        }
        Ok(t)
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// Parse shell output. Never blocks.
    pub fn feed(&mut self, bytes: &[u8]) {
        // SAFETY: valid terminal handle; slice pointer/len valid for the call.
        unsafe { sys::ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) }
    }

    /// Bytes the terminal wants written back to the shell (answers to queries). Drains them.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies.0)
    }

    /// Resize the grid. `cell_px` is the cell size in pixels (used for pixel-size reports).
    pub fn resize(&mut self, cols: u16, rows: u16, cell_px: (u32, u32)) -> Result<(), VtError> {
        // SAFETY: valid terminal handle.
        check(unsafe {
            sys::ghostty_terminal_resize(self.term, cols.max(1), rows.max(1), cell_px.0, cell_px.1)
        })?;
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        Ok(())
    }

    /// Scroll the viewport by `delta` lines (negative = up into scrollback).
    pub fn scroll_viewport(&mut self, delta: isize) -> Result<(), VtError> {
        let behavior = sys::GhosttyTerminalScrollViewport {
            tag: sys::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA,
            value: sys::GhosttyTerminalScrollViewportValue { delta },
        };
        // SAFETY: valid terminal handle; value matches the tag.
        check(unsafe { sys::ghostty_terminal_scroll_viewport(self.term, behavior) })
    }

    /// Jump the viewport back to the live screen (bottom).
    pub fn scroll_to_bottom(&mut self) -> Result<(), VtError> {
        let behavior = sys::GhosttyTerminalScrollViewport {
            tag: sys::GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM,
            value: sys::GhosttyTerminalScrollViewportValue { _padding: [0; 2] },
        };
        // SAFETY: valid terminal handle.
        check(unsafe { sys::ghostty_terminal_scroll_viewport(self.term, behavior) })
    }

    /// Whether the shell enabled bracketed paste (DEC mode 2004).
    pub fn bracketed_paste(&self) -> bool {
        let mut cfg = sys::GhosttyTerminalModeConfig {
            mode: sys::GHOSTTY_MODE_BRACKETED_PASTE,
            value: false,
        };
        // SAFETY: valid terminal handle; `cfg` matches GHOSTTY_TERMINAL_DATA_MODE's layout.
        let rc = unsafe {
            sys::ghostty_terminal_get(
                self.term,
                sys::GHOSTTY_TERMINAL_DATA_MODE,
                (&raw mut cfg).cast(),
            )
        };
        rc == sys::GHOSTTY_SUCCESS && cfg.value
    }

    /// Encode a key event into the bytes the shell expects, honouring the terminal's current
    /// modes (cursor-key application mode, Kitty keyboard protocol, ...). Appends to `out`.
    pub fn encode_key(&mut self, ev: &KeyEvent<'_>, out: &mut Vec<u8>) -> Result<(), VtError> {
        let action = match ev.action {
            KeyAction::Press => sys::GHOSTTY_KEY_ACTION_PRESS,
            KeyAction::Repeat => sys::GHOSTTY_KEY_ACTION_REPEAT,
            KeyAction::Release => sys::GHOSTTY_KEY_ACTION_RELEASE,
        };
        let text = ev.text.unwrap_or("");
        let mut buf = [0u8; 128];
        let mut written = 0usize;
        // SAFETY: handles are valid; `text` outlives the encode call that reads it.
        unsafe {
            check(sys::ghostty_key_encoder_set_from_terminal(
                self.key_encoder,
                self.term,
            ))?;
            check(sys::ghostty_key_event_set_key(self.key_event, ev.key.0))?;
            check(sys::ghostty_key_event_set_action(self.key_event, action))?;
            check(sys::ghostty_key_event_set_mods(
                self.key_event,
                ev.mods.bits(),
            ))?;
            check(sys::ghostty_key_event_set_consumed_mods(self.key_event, 0))?;
            check(sys::ghostty_key_event_set_unshifted_codepoint(
                self.key_event,
                ev.unshifted,
            ))?;
            check(sys::ghostty_key_event_set_utf8(
                self.key_event,
                sys::GhosttyString {
                    ptr: text.as_ptr(),
                    len: text.len(),
                },
            ))?;
            check(sys::ghostty_key_encoder_encode(
                self.key_encoder,
                self.key_event,
                buf.as_mut_ptr(),
                buf.len(),
                &mut written,
            ))?;
        }
        out.extend_from_slice(&buf[..written]);
        Ok(())
    }

    /// Copy every row changed since the previous call into `out` and report what changed.
    pub fn snapshot(&mut self, out: &mut GridSnapshot) -> Result<Damage, VtError> {
        // SAFETY: all handles valid and owned by `self`; out-pointers match the documented
        // types of each data key; row/cell data is only read before the next update.
        unsafe {
            check(sys::ghostty_render_state_update(self.state, self.term))?;

            let mut dirty: i32 = 0;
            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_DIRTY,
                (&raw mut dirty).cast(),
            ))?;

            let mut colors: sys::GhosttyRenderStateColors = core::mem::zeroed();
            colors.size = core::mem::size_of::<sys::GhosttyRenderStateColors>();
            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_COLORS,
                (&raw mut colors).cast(),
            ))?;
            let mut cursor = sys::GhosttyRenderStateCursor {
                size: core::mem::size_of::<sys::GhosttyRenderStateCursor>(),
                ..Default::default()
            };
            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_CURSOR,
                (&raw mut cursor).cast(),
            ))?;

            let mut rows: u16 = 0;
            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_ROWS,
                (&raw mut rows).cast(),
            ))?;
            let mut cols: u16 = 0;
            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_COLS,
                (&raw mut cols).cast(),
            ))?;

            let default_fg = Rgb::from(colors.foreground);
            let default_bg = Rgb::from(colors.background);
            let full = dirty == sys::GHOSTTY_RENDER_STATE_DIRTY_FULL
                || out.rows.len() != rows as usize
                || out.cols != cols
                || out.default_fg != default_fg
                || out.default_bg != default_bg;
            out.cols = cols;
            out.default_fg = default_fg;
            out.default_bg = default_bg;
            out.rows.resize_with(rows as usize, Row::default);
            out.cursor = Cursor {
                visible: cursor.visible && cursor.viewport_has_value,
                x: cursor.viewport_x,
                y: cursor.viewport_y,
            };

            let mut damage = Damage {
                full,
                rows: Vec::new(),
            };
            if dirty == sys::GHOSTTY_RENDER_STATE_DIRTY_FALSE && !full {
                return Ok(damage);
            }

            check(sys::ghostty_render_state_get(
                self.state,
                sys::GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                (&raw mut self.row_iter).cast(),
            ))?;
            let mut y: u16 = 0;
            while sys::ghostty_render_state_row_iterator_next(self.row_iter) {
                let mut row_dirty = false;
                check(sys::ghostty_render_state_row_get(
                    self.row_iter,
                    sys::GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY,
                    (&raw mut row_dirty).cast(),
                ))?;
                if (full || row_dirty) && (y as usize) < out.rows.len() {
                    self.read_row(&mut out.rows[y as usize], default_fg, default_bg)?;
                    damage.rows.push(y);
                    let clean = false;
                    check(sys::ghostty_render_state_row_set(
                        self.row_iter,
                        sys::GHOSTTY_RENDER_STATE_ROW_OPT_DIRTY,
                        (&raw const clean).cast(),
                    ))?;
                }
                y += 1;
            }
            let clean = sys::GHOSTTY_RENDER_STATE_DIRTY_FALSE;
            check(sys::ghostty_render_state_set(
                self.state,
                sys::GHOSTTY_RENDER_STATE_OPT_DIRTY,
                (&raw const clean).cast(),
            ))?;
            Ok(damage)
        }
    }

    /// Read the iterator's current row into `row`.
    ///
    /// # Safety
    /// `self.row_iter` must be positioned on a valid row of the current render state.
    unsafe fn read_row(&mut self, row: &mut Row, fg: Rgb, bg: Rgb) -> Result<(), VtError> {
        row.cells.clear();
        row.codepoints.clear();
        // SAFETY: guaranteed by the caller; out-pointers match each key's documented type.
        unsafe {
            check(sys::ghostty_render_state_row_get(
                self.row_iter,
                sys::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                (&raw mut self.row_cells).cast(),
            ))?;
            while sys::ghostty_render_state_row_cells_next(self.row_cells) {
                let mut cell = Cell {
                    fg,
                    bg,
                    ..Default::default()
                };

                let mut raw: sys::GhosttyCell = 0;
                check(sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
                    (&raw mut raw).cast(),
                ))?;
                let mut wide: i32 = 0;
                check(sys::ghostty_cell_get(
                    raw,
                    sys::GHOSTTY_CELL_DATA_WIDE,
                    (&raw mut wide).cast(),
                ))?;
                cell.width = match wide {
                    sys::GHOSTTY_CELL_WIDE_WIDE => Width::Wide,
                    sys::GHOSTTY_CELL_WIDE_SPACER_TAIL | sys::GHOSTTY_CELL_WIDE_SPACER_HEAD => {
                        Width::Spacer
                    }
                    _ => Width::Narrow,
                };

                let mut style: sys::GhosttyStyle = core::mem::zeroed();
                check(sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
                    (&raw mut style).cast(),
                ))?;
                cell.flags = CellFlags(style.flags);

                let mut c = sys::GhosttyColorRgb::default();
                if sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR,
                    (&raw mut c).cast(),
                ) == sys::GHOSTTY_SUCCESS
                {
                    cell.fg = c.into();
                }
                if sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR,
                    (&raw mut c).cast(),
                ) == sys::GHOSTTY_SUCCESS
                {
                    cell.bg = c.into();
                }
                let mut selected = false;
                if sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED,
                    (&raw mut selected).cast(),
                ) == sys::GHOSTTY_SUCCESS
                    && selected
                {
                    cell.flags.0 |= CellFlags::SELECTED;
                }

                // Graphemes: retry once with a buffer of the exact size if it did not fit.
                let start = row.codepoints.len();
                let mut buf = sys::GhosttyCodepointBuffer {
                    ptr: self.cp_scratch.as_mut_ptr(),
                    cap: self.cp_scratch.len(),
                    len: 0,
                };
                let mut rc = sys::ghostty_render_state_row_cells_get(
                    self.row_cells,
                    sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
                    (&raw mut buf).cast(),
                );
                if rc == sys::GHOSTTY_OUT_OF_SPACE {
                    self.cp_scratch
                        .resize(buf.len.max(self.cp_scratch.len() * 2), 0);
                    buf = sys::GhosttyCodepointBuffer {
                        ptr: self.cp_scratch.as_mut_ptr(),
                        cap: self.cp_scratch.len(),
                        len: 0,
                    };
                    rc = sys::ghostty_render_state_row_cells_get(
                        self.row_cells,
                        sys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
                        (&raw mut buf).cast(),
                    );
                }
                check(rc)?;
                row.codepoints
                    .extend_from_slice(&self.cp_scratch[..buf.len]);
                cell.cp_start = start as u32;
                cell.cp_len = buf.len as u16;
                row.cells.push(cell);
            }
        }
        Ok(())
    }

    /// Set the default foreground, background and cursor colours (the colour scheme).
    /// Takes effect on the next snapshot, which is a full one.
    pub fn set_default_colors(&mut self, fg: Rgb, bg: Rgb) -> Result<(), VtError> {
        let rgb = |c: Rgb| sys::GhosttyColorRgb {
            r: c.r,
            g: c.g,
            b: c.b,
        };
        for (opt, c) in [
            (sys::GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, fg),
            (sys::GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, bg),
            (sys::GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, fg),
        ] {
            let v = rgb(c);
            // SAFETY: valid terminal handle; the option reads one GhosttyColorRgb, copied.
            check(unsafe { sys::ghostty_terminal_set(self.term, opt, (&raw const v).cast()) })?;
        }
        self.invalidate();
        Ok(())
    }

    /// Title set by the shell (OSC 0/2); empty when none was set.
    pub fn title(&self) -> String {
        let mut s = sys::GhosttyString {
            ptr: ptr::null(),
            len: 0,
        };
        // SAFETY: valid terminal handle; the borrowed string is copied before any mutation.
        let rc = unsafe {
            sys::ghostty_terminal_get(
                self.term,
                sys::GHOSTTY_TERMINAL_DATA_TITLE,
                (&raw mut s).cast(),
            )
        };
        if rc != sys::GHOSTTY_SUCCESS || s.ptr.is_null() || s.len == 0 {
            return String::new();
        }
        // SAFETY: `ptr..ptr+len` is valid until the next mutating call (none in between).
        let bytes = unsafe { core::slice::from_raw_parts(s.ptr, s.len) };
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// Mark the whole screen dirty: the next snapshot rewrites every row.
    pub fn invalidate(&mut self) {
        // SAFETY: valid render state handle.
        unsafe {
            let full = sys::GHOSTTY_RENDER_STATE_DIRTY_FULL;
            let _ = sys::ghostty_render_state_set(
                self.state,
                sys::GHOSTTY_RENDER_STATE_OPT_DIRTY,
                (&raw const full).cast(),
            );
        }
    }

    /// Plain text of the visible screen, one line per row, trailing blanks trimmed.
    /// Test and diagnostic helper; the renderer uses [`Terminal::snapshot`].
    pub fn screen_text(&mut self) -> String {
        let mut grid = GridSnapshot::default();
        if self.snapshot(&mut grid).is_err() {
            return String::new();
        }
        // The fresh snapshot above consumed the dirty flags; mark everything dirty again so
        // the renderer's next snapshot is complete.
        self.invalidate();
        let mut text = String::new();
        for row in &grid.rows {
            let mut line = String::new();
            for cell in &row.cells {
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
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // SAFETY: each handle is either null (never created) or owned exclusively by `self`.
        unsafe {
            if !self.key_encoder.is_null() {
                sys::ghostty_key_encoder_free(self.key_encoder);
            }
            if !self.key_event.is_null() {
                sys::ghostty_key_event_free(self.key_event);
            }
            if !self.row_cells.is_null() {
                sys::ghostty_render_state_row_cells_free(self.row_cells);
            }
            if !self.row_iter.is_null() {
                sys::ghostty_render_state_row_iterator_free(self.row_iter);
            }
            if !self.state.is_null() {
                sys::ghostty_render_state_free(self.state);
            }
            if !self.term.is_null() {
                sys::ghostty_terminal_free(self.term);
            }
        }
    }
}

#[cfg(test)]
mod tests;
