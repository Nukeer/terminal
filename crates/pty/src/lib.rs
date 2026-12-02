//! Pseudoterminal layer (`contracts/pty.md`): ConPTY on Windows, `openpty` on Unix.
//!
//! Cycle 001 T0: surface declared so tests can be written first; bodies land in T3.
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

/// Program to run. `None` in [`Pty::spawn`] means the user's default shell.
#[derive(Debug, Clone, Default)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug)]
pub enum PtyError {
    Io(io::Error),
    Unsupported(&'static str),
}

/// A child process attached to a pseudoterminal.
pub struct Pty {
    _private: (),
}

impl Pty {
    pub fn spawn(_cmd: Option<&CommandSpec>, _size: PtySize) -> Result<Self, PtyError> {
        todo!("cycle 001 T3")
    }

    /// Blocking reader of the child's output (used by the reader thread).
    pub fn reader(&self) -> Result<Box<dyn io::Read + Send>, PtyError> {
        todo!("cycle 001 T3")
    }

    pub fn writer(&self) -> Result<Box<dyn io::Write + Send>, PtyError> {
        todo!("cycle 001 T3")
    }

    pub fn resize(&self, _size: PtySize) -> Result<(), PtyError> {
        todo!("cycle 001 T3")
    }
}
