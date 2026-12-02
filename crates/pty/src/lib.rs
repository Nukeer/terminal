//! Pseudoterminal layer (`contracts/pty.md`): ConPTY on Windows, `openpty` on Unix.
//!
//! Written in-house (ADR 0002) so the Windows path can later opt into ConPTY passthrough
//! (research §2) without depending on a third-party crate's choices.
use std::io;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
use windows as imp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

/// Program to run. `None` in [`Pty::spawn`] means the user's default shell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug)]
pub enum PtyError {
    Io(io::Error),
    InvalidSize(PtySize),
}

impl std::fmt::Display for PtyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PtyError::Io(e) => write!(f, "pseudoterminal I/O error: {e}"),
            PtyError::InvalidSize(s) => write!(f, "invalid terminal size {}x{}", s.cols, s.rows),
        }
    }
}
impl std::error::Error for PtyError {}

impl From<io::Error> for PtyError {
    fn from(e: io::Error) -> Self {
        PtyError::Io(e)
    }
}

/// The user's default shell for this platform (`contracts/pty.md`).
pub fn default_shell() -> CommandSpec {
    imp::default_shell()
}

/// A child process attached to a pseudoterminal. Dropping it closes the pseudoterminal,
/// which ends the child's session.
pub struct Pty {
    inner: imp::Pty,
}

impl Pty {
    pub fn spawn(cmd: Option<&CommandSpec>, size: PtySize) -> Result<Self, PtyError> {
        if size.cols == 0 || size.rows == 0 {
            return Err(PtyError::InvalidSize(size));
        }
        let shell;
        let cmd = match cmd {
            Some(c) => c,
            None => {
                shell = default_shell();
                &shell
            }
        };
        Ok(Pty {
            inner: imp::Pty::spawn(cmd, size)?,
        })
    }

    /// Blocking reader of the child's output (used by the reader thread).
    /// Returns end-of-file once the child exits and the pseudoterminal is closed.
    pub fn reader(&self) -> Result<Box<dyn io::Read + Send>, PtyError> {
        Ok(self.inner.reader()?)
    }

    pub fn writer(&self) -> Result<Box<dyn io::Write + Send>, PtyError> {
        Ok(self.inner.writer()?)
    }

    pub fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        if size.cols == 0 || size.rows == 0 {
            return Err(PtyError::InvalidSize(size));
        }
        Ok(self.inner.resize(size)?)
    }

    /// Exit code if the child has exited, `None` while it runs.
    pub fn try_wait(&mut self) -> Result<Option<i32>, PtyError> {
        Ok(self.inner.try_wait()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::{Duration, Instant};

    fn read_until(pty: &Pty, needle: &str, timeout: Duration) -> String {
        let mut reader = pty.reader().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(50)) {
                seen.extend(chunk);
                if String::from_utf8_lossy(&seen).contains(needle) {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&seen).into_owned()
    }

    #[test]
    fn zero_size_is_rejected() {
        let err = Pty::spawn(None, PtySize { cols: 0, rows: 24 }).err();
        assert!(matches!(err, Some(PtyError::InvalidSize(_))));
    }

    #[test]
    fn child_output_reaches_the_reader() {
        let cmd = if cfg!(windows) {
            CommandSpec {
                program: "cmd.exe".into(),
                args: vec!["/c".into(), "echo pty-ok".into()],
            }
        } else {
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "echo pty-ok".into()],
            }
        };
        let pty = Pty::spawn(Some(&cmd), PtySize { cols: 80, rows: 24 }).unwrap();
        let out = read_until(&pty, "pty-ok", Duration::from_secs(10));
        assert!(out.contains("pty-ok"), "output was {out:?}");
    }

    #[test]
    fn exit_code_is_reported() {
        let cmd = if cfg!(windows) {
            CommandSpec {
                program: "cmd.exe".into(),
                args: vec!["/c".into(), "exit 3".into()],
            }
        } else {
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "exit 3".into()],
            }
        };
        let mut pty = Pty::spawn(Some(&cmd), PtySize { cols: 80, rows: 24 }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(code) = pty.try_wait().unwrap() {
                assert_eq!(code, 3);
                break;
            }
            assert!(Instant::now() < deadline, "child never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn resize_is_seen_by_the_child() {
        let pty = Pty::spawn(None, PtySize { cols: 80, rows: 24 }).unwrap();
        pty.resize(PtySize {
            cols: 100,
            rows: 30,
        })
        .unwrap();
        let probe: &[u8] = if cfg!(windows) {
            b"echo cols=$($Host.UI.RawUI.WindowSize.Width)\r"
        } else {
            b"echo cols=$(tput cols)\n"
        };
        let mut w = pty.writer().unwrap();
        w.write_all(probe).unwrap();
        let out = read_until(&pty, "cols=100", Duration::from_secs(15));
        assert!(out.contains("cols=100"), "output was {out:?}");
    }

    use std::io::Write;
}
