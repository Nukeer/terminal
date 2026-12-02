//! Raw FFI (Foreign Function Interface) bindings to libghostty-vt 1.0.x.
//!
//! Hand-written subset of `<ghostty/vt.h>`, only what `term-vt` uses. Every item mirrors the
//! C header 1:1; layouts are checked by the tests at the bottom. Nothing outside `term-vt`
//! may depend on this crate (`contracts/vt.md`).
#![allow(non_camel_case_types, non_snake_case)]

use core::ffi::c_void;

pub type GhosttyResult = i32;
pub const GHOSTTY_SUCCESS: GhosttyResult = 0;
pub const GHOSTTY_OUT_OF_MEMORY: GhosttyResult = -1;
pub const GHOSTTY_INVALID_VALUE: GhosttyResult = -2;
pub const GHOSTTY_OUT_OF_SPACE: GhosttyResult = -3;
pub const GHOSTTY_NO_VALUE: GhosttyResult = -4;

macro_rules! opaque {
    ($impl:ident, $handle:ident) => {
        #[repr(C)]
        pub struct $impl {
            _private: [u8; 0],
        }
        pub type $handle = *mut $impl;
    };
}
opaque!(GhosttyTerminalImpl, GhosttyTerminal);
opaque!(GhosttyRenderStateImpl, GhosttyRenderState);
opaque!(
    GhosttyRenderStateRowIteratorImpl,
    GhosttyRenderStateRowIterator
);
opaque!(GhosttyRenderStateRowCellsImpl, GhosttyRenderStateRowCells);

/// Opaque here: we always pass NULL (the library's default allocator).
#[repr(C)]
pub struct GhosttyAllocator {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhosttyColorRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyCodepointBuffer {
    pub ptr: *mut u32,
    pub cap: usize,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union GhosttyStyleColorValue {
    pub palette: u8,
    pub rgb: GhosttyColorRgb,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyStyleColor {
    pub tag: u8,
    pub value: GhosttyStyleColorValue,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyStyle {
    pub fg_color: GhosttyStyleColor,
    pub bg_color: GhosttyStyleColor,
    pub underline_color: GhosttyStyleColor,
    pub flags: u16,
    pub reserved: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union GhosttyTerminalScrollViewportValue {
    pub delta: isize,
    pub row: usize,
    pub _padding: [u64; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyTerminalScrollViewport {
    pub tag: i32,
    pub value: GhosttyTerminalScrollViewportValue,
}
pub const GHOSTTY_TERMINAL_SCROLL_VIEWPORT_TOP: i32 = 0;
pub const GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM: i32 = 1;
pub const GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GhosttyRenderStateCursor {
    pub size: usize,
    pub viewport_has_value: bool,
    pub viewport_x: u16,
    pub viewport_y: u16,
    pub wide_tail: bool,
    pub visible: bool,
    pub blinking: bool,
    pub password_input: bool,
    pub visual_style: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyRenderStateColors {
    pub size: usize,
    pub background: GhosttyColorRgb,
    pub foreground: GhosttyColorRgb,
    pub cursor: GhosttyColorRgb,
    pub cursor_has_value: bool,
    pub palette: [GhosttyColorRgb; 256],
}

/// Callback for replies the terminal must send back to the shell (DA, DSR, ...).
pub type GhosttyTerminalWritePtyFn =
    Option<unsafe extern "C" fn(GhosttyTerminal, *mut c_void, *const u8, usize)>;

// GhosttyTerminalOption
pub const GHOSTTY_TERMINAL_OPT_USERDATA: i32 = 1;
pub const GHOSTTY_TERMINAL_OPT_WRITE_PTY: i32 = 2;
pub const GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND: i32 = 12;
pub const GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND: i32 = 13;
pub const GHOSTTY_TERMINAL_OPT_COLOR_CURSOR: i32 = 14;
pub const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES: i32 = 28;
pub const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES: i32 = 29;
// GhosttyTerminalData
pub const GHOSTTY_TERMINAL_DATA_COLS: i32 = 1;
pub const GHOSTTY_TERMINAL_DATA_ROWS: i32 = 2;
pub const GHOSTTY_TERMINAL_DATA_CURSOR_X: i32 = 3;
pub const GHOSTTY_TERMINAL_DATA_CURSOR_Y: i32 = 4;
pub const GHOSTTY_TERMINAL_DATA_TITLE: i32 = 12;
// GhosttyRenderStateData
pub const GHOSTTY_RENDER_STATE_DATA_COLS: i32 = 1;
pub const GHOSTTY_RENDER_STATE_DATA_ROWS: i32 = 2;
pub const GHOSTTY_RENDER_STATE_DATA_DIRTY: i32 = 3;
pub const GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR: i32 = 4;
pub const GHOSTTY_RENDER_STATE_DATA_CURSOR: i32 = 18;
pub const GHOSTTY_RENDER_STATE_DATA_COLORS: i32 = 19;
// GhosttyRenderStateDirty
pub const GHOSTTY_RENDER_STATE_DIRTY_FALSE: i32 = 0;
pub const GHOSTTY_RENDER_STATE_DIRTY_PARTIAL: i32 = 1;
pub const GHOSTTY_RENDER_STATE_DIRTY_FULL: i32 = 2;
// GhosttyRenderStateOption / RowData / RowOption
pub const GHOSTTY_RENDER_STATE_OPT_DIRTY: i32 = 1;
pub const GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY: i32 = 1;
pub const GHOSTTY_RENDER_STATE_ROW_DATA_CELLS: i32 = 3;
pub const GHOSTTY_RENDER_STATE_ROW_OPT_DIRTY: i32 = 1;
// GhosttyRenderStateRowCellsData
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE: i32 = 2;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_LEN: i32 = 3;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF: i32 = 4;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR: i32 = 5;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR: i32 = 6;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED: i32 = 7;

unsafe extern "C" {
    pub fn ghostty_terminal_new(
        allocator: *const GhosttyAllocator,
        terminal: *mut GhosttyTerminal,
        cols: u16,
        rows: u16,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_free(terminal: GhosttyTerminal);
    pub fn ghostty_terminal_reset(terminal: GhosttyTerminal);
    pub fn ghostty_terminal_resize(
        terminal: GhosttyTerminal,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_set(
        terminal: GhosttyTerminal,
        option: i32,
        value: *const c_void,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_vt_write(terminal: GhosttyTerminal, data: *const u8, len: usize);
    pub fn ghostty_terminal_scroll_viewport(
        terminal: GhosttyTerminal,
        behavior: GhosttyTerminalScrollViewport,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_get(
        terminal: GhosttyTerminal,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;

    pub fn ghostty_render_state_new(
        allocator: *const GhosttyAllocator,
        state: *mut GhosttyRenderState,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_free(state: GhosttyRenderState);
    pub fn ghostty_render_state_update(
        state: GhosttyRenderState,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_get(
        state: GhosttyRenderState,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_set(
        state: GhosttyRenderState,
        option: i32,
        value: *const c_void,
    ) -> GhosttyResult;

    pub fn ghostty_render_state_row_iterator_new(
        allocator: *const GhosttyAllocator,
        out_iterator: *mut GhosttyRenderStateRowIterator,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_row_iterator_free(iterator: GhosttyRenderStateRowIterator);
    pub fn ghostty_render_state_row_iterator_next(iterator: GhosttyRenderStateRowIterator) -> bool;
    pub fn ghostty_render_state_row_get(
        iterator: GhosttyRenderStateRowIterator,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_row_set(
        iterator: GhosttyRenderStateRowIterator,
        option: i32,
        value: *const c_void,
    ) -> GhosttyResult;

    pub fn ghostty_render_state_row_cells_new(
        allocator: *const GhosttyAllocator,
        out_cells: *mut GhosttyRenderStateRowCells,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_row_cells_next(cells: GhosttyRenderStateRowCells) -> bool;
    pub fn ghostty_render_state_row_cells_get(
        cells: GhosttyRenderStateRowCells,
        data: i32,
        out: *mut c_void,
    ) -> GhosttyResult;
    pub fn ghostty_render_state_row_cells_free(cells: GhosttyRenderStateRowCells);
}

// --- cells (screen.h) and style flags (style.h) ---------------------------------------

/// Packed cell value; decode only through `ghostty_cell_get`.
pub type GhosttyCell = u64;
pub const GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW: i32 = 1;
pub const GHOSTTY_CELL_DATA_WIDE: i32 = 3;
pub const GHOSTTY_CELL_WIDE_NARROW: i32 = 0;
pub const GHOSTTY_CELL_WIDE_WIDE: i32 = 1;
pub const GHOSTTY_CELL_WIDE_SPACER_TAIL: i32 = 2;
pub const GHOSTTY_CELL_WIDE_SPACER_HEAD: i32 = 3;

pub const GHOSTTY_STYLE_FLAG_BOLD: u16 = 1 << 0;
pub const GHOSTTY_STYLE_FLAG_ITALIC: u16 = 1 << 1;
pub const GHOSTTY_STYLE_FLAG_FAINT: u16 = 1 << 2;
pub const GHOSTTY_STYLE_FLAG_BLINK: u16 = 1 << 3;
pub const GHOSTTY_STYLE_FLAG_INVERSE: u16 = 1 << 4;
pub const GHOSTTY_STYLE_FLAG_INVISIBLE: u16 = 1 << 5;
pub const GHOSTTY_STYLE_FLAG_STRIKETHROUGH: u16 = 1 << 6;
pub const GHOSTTY_STYLE_UNDERLINE_SHIFT: u16 = 8;
pub const GHOSTTY_STYLE_UNDERLINE_MASK: u16 = 0x7 << GHOSTTY_STYLE_UNDERLINE_SHIFT;

unsafe extern "C" {
    pub fn ghostty_cell_get(cell: GhosttyCell, data: i32, out: *mut c_void) -> GhosttyResult;
}

// --- modes (modes.h) -----------------------------------------------------------------------

/// Packed mode: low 15 bits = mode number, bit 15 = ANSI (vs DEC private).
pub type GhosttyMode = u16;
pub const fn ghostty_mode_new(value: u16, ansi: bool) -> GhosttyMode {
    (value & 0x7FFF) | ((ansi as u16) << 15)
}
pub const GHOSTTY_MODE_BRACKETED_PASTE: GhosttyMode = ghostty_mode_new(2004, false);
pub const GHOSTTY_TERMINAL_DATA_MODE: i32 = 37;

/// In/out for `GHOSTTY_TERMINAL_DATA_MODE`: set `mode`, read `value`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GhosttyTerminalModeConfig {
    pub mode: GhosttyMode,
    pub value: bool,
}

// --- key encoding (key/event.h, key/encoder.h) -------------------------------------------

opaque!(GhosttyKeyEventImpl, GhosttyKeyEvent);
opaque!(GhosttyKeyEncoderImpl, GhosttyKeyEncoder);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyString {
    pub ptr: *const u8,
    pub len: usize,
}

/// `GhosttyKey` values follow the W3C UI Events `code` order; see key/event.h.
pub type GhosttyKey = i32;
pub const GHOSTTY_KEY_ACTION_RELEASE: i32 = 0;
pub const GHOSTTY_KEY_ACTION_PRESS: i32 = 1;
pub const GHOSTTY_KEY_ACTION_REPEAT: i32 = 2;
pub const GHOSTTY_MODS_SHIFT: u16 = 1 << 0;
pub const GHOSTTY_MODS_CTRL: u16 = 1 << 1;
pub const GHOSTTY_MODS_ALT: u16 = 1 << 2;
pub const GHOSTTY_MODS_SUPER: u16 = 1 << 3;

unsafe extern "C" {
    pub fn ghostty_key_event_new(
        allocator: *const GhosttyAllocator,
        event: *mut GhosttyKeyEvent,
    ) -> GhosttyResult;
    pub fn ghostty_key_event_free(event: GhosttyKeyEvent);
    pub fn ghostty_key_event_set_action(event: GhosttyKeyEvent, action: i32) -> GhosttyResult;
    pub fn ghostty_key_event_set_key(event: GhosttyKeyEvent, key: GhosttyKey) -> GhosttyResult;
    pub fn ghostty_key_event_set_mods(event: GhosttyKeyEvent, mods: u16) -> GhosttyResult;
    pub fn ghostty_key_event_set_consumed_mods(event: GhosttyKeyEvent, mods: u16) -> GhosttyResult;
    pub fn ghostty_key_event_set_utf8(event: GhosttyKeyEvent, utf8: GhosttyString)
    -> GhosttyResult;
    pub fn ghostty_key_event_set_unshifted_codepoint(
        event: GhosttyKeyEvent,
        codepoint: u32,
    ) -> GhosttyResult;

    pub fn ghostty_key_encoder_new(
        allocator: *const GhosttyAllocator,
        encoder: *mut GhosttyKeyEncoder,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_free(encoder: GhosttyKeyEncoder);
    pub fn ghostty_key_encoder_set_from_terminal(
        encoder: GhosttyKeyEncoder,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_key_encoder_encode(
        encoder: GhosttyKeyEncoder,
        event: GhosttyKeyEvent,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;
    use core::ptr;

    #[test]
    fn layouts_match_c_header() {
        assert_eq!(size_of::<GhosttyColorRgb>(), 3);
        assert_eq!(size_of::<GhosttyStyleColor>(), 4);
        assert_eq!(size_of::<GhosttyStyle>(), 16);
        assert_eq!(size_of::<GhosttyTerminalScrollViewport>(), 24);
    }

    /// T1 smoke test: create a terminal, feed "hi", read the first two cells back.
    #[test]
    fn smoke_feed_and_read_first_cells() {
        unsafe {
            let mut term: GhosttyTerminal = ptr::null_mut();
            assert_eq!(
                ghostty_terminal_new(ptr::null(), &mut term, 80, 24),
                GHOSTTY_SUCCESS
            );
            let input = b"hi";
            ghostty_terminal_vt_write(term, input.as_ptr(), input.len());

            let mut x: u16 = 0;
            let rc =
                ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_CURSOR_X, (&raw mut x).cast());
            assert_eq!(rc, GHOSTTY_SUCCESS);
            assert_eq!(x, 2, "cursor advanced past 'hi'");

            let mut state: GhosttyRenderState = ptr::null_mut();
            assert_eq!(
                ghostty_render_state_new(ptr::null(), &mut state),
                GHOSTTY_SUCCESS
            );
            assert_eq!(ghostty_render_state_update(state, term), GHOSTTY_SUCCESS);

            let mut rows: GhosttyRenderStateRowIterator = ptr::null_mut();
            assert_eq!(
                ghostty_render_state_row_iterator_new(ptr::null(), &mut rows),
                GHOSTTY_SUCCESS
            );
            let rc = ghostty_render_state_get(
                state,
                GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                (&raw mut rows).cast(),
            );
            assert_eq!(rc, GHOSTTY_SUCCESS);
            assert!(ghostty_render_state_row_iterator_next(rows));

            let mut cells: GhosttyRenderStateRowCells = ptr::null_mut();
            assert_eq!(
                ghostty_render_state_row_cells_new(ptr::null(), &mut cells),
                GHOSTTY_SUCCESS
            );
            let rc = ghostty_render_state_row_get(
                rows,
                GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                (&raw mut cells).cast(),
            );
            assert_eq!(rc, GHOSTTY_SUCCESS);

            let mut text = String::new();
            for _ in 0..2 {
                assert!(ghostty_render_state_row_cells_next(cells));
                let mut cps = [0u32; 8];
                let mut buf = GhosttyCodepointBuffer {
                    ptr: cps.as_mut_ptr(),
                    cap: cps.len(),
                    len: 0,
                };
                let rc = ghostty_render_state_row_cells_get(
                    cells,
                    GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
                    (&raw mut buf).cast(),
                );
                assert_eq!(rc, GHOSTTY_SUCCESS);
                text.extend(cps[..buf.len].iter().filter_map(|&c| char::from_u32(c)));
            }
            assert_eq!(text, "hi");

            ghostty_render_state_row_cells_free(cells);
            ghostty_render_state_row_iterator_free(rows);
            ghostty_render_state_free(state);
            ghostty_terminal_free(term);
        }
    }
}
