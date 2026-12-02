//! Safe terminal-emulation core over libghostty-vt (ADR 0001, `contracts/vt.md`).
//!
//! Cycle 001 T0: the public surface is declared so tests can be written first;
//! bodies land in T2.

/// Errors from the emulation core. The C side never panics across the boundary.
#[derive(Debug)]
pub enum VtError {
    /// libghostty-vt returned a non-success result code.
    Ffi(i32),
}

/// One terminal instance (grid + scrollback + modes).
pub struct Terminal {
    _private: (),
}

impl Terminal {
    pub fn new(_cols: u16, _rows: u16, _scrollback_lines: usize) -> Result<Self, VtError> {
        todo!("cycle 001 T2")
    }

    /// Parse shell output. Never blocks.
    pub fn feed(&mut self, _bytes: &[u8]) {
        todo!("cycle 001 T2")
    }

    pub fn resize(&mut self, _cols: u16, _rows: u16) {
        todo!("cycle 001 T2")
    }

    /// Plain text of the visible screen, one line per row, trailing blanks trimmed.
    /// Test and diagnostic helper; the renderer uses snapshots (T2).
    pub fn screen_text(&mut self) -> String {
        todo!("cycle 001 T2")
    }
}
