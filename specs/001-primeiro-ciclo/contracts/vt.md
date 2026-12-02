# Contract — `vt` (terminal emulation core)

Safe Rust boundary over libghostty-vt (ADR 0001). Nothing outside `crates/vt` and
`crates/vt-sys` may call the C ABI (Application Binary Interface) directly.

```rust
pub struct Terminal { /* owns the libghostty-vt handle */ }

impl Terminal {
    pub fn new(cols: u16, rows: u16, scrollback_lines: usize) -> Result<Self, VtError>;
    /// Parse shell output. Never blocks, never allocates per byte.
    pub fn feed(&mut self, bytes: &[u8]);
    pub fn resize(&mut self, cols: u16, rows: u16);
    /// Copy rows changed since the last call into `out`; returns cursor + damage info.
    pub fn snapshot(&mut self, out: &mut GridSnapshot) -> Damage;
    pub fn scroll_viewport(&mut self, delta_lines: i32);
    /// Encode a key event into the bytes the shell expects (respects application modes).
    pub fn encode_key(&self, key: KeyEvent, out: &mut Vec<u8>);
    pub fn bracketed_paste(&self) -> bool;
}

pub struct Cell { pub grapheme: GraphemeId, pub fg: Rgb, pub bg: Rgb, pub flags: CellFlags, pub width: u8 }
```

Invariants: `snapshot` after `feed` reflects every byte fed; a `resize` followed by
`snapshot` reports full damage. Errors from the C side map to `VtError`, never panic.
Fallback implementation (`vte`) must satisfy the same contract tests.
