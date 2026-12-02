//! Bytes to the shell, written by a thread of their own.
//!
//! Neither the window thread nor the reader thread may ever block on the shell's input pipe.
//! If they did, a large paste or a flood of terminal queries (`ESC[6n` from `cat` of a
//! hostile file) could fill the pipe while nobody drains the shell's output, and the window
//! would hang for good (review and security findings of cycle 001).
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

/// Replies the emulator owes the shell are dropped while this many bytes are still queued.
/// A program that never reads its input cannot make the terminal hoard answers.
pub const REPLY_BACKLOG: usize = 64 * 1024;

#[derive(Clone)]
pub struct ShellInput {
    tx: mpsc::Sender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
}

impl ShellInput {
    pub fn spawn(mut writer: Box<dyn Write + Send>) -> ShellInput {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let queued = Arc::new(AtomicUsize::new(0));
        let q = queued.clone();
        std::thread::Builder::new()
            .name("pty-writer".into())
            .spawn(move || {
                for buf in rx {
                    let ok = writer.write_all(&buf).and_then(|()| writer.flush()).is_ok();
                    q.fetch_sub(buf.len(), Ordering::AcqRel);
                    if !ok {
                        break; // shell gone; the watcher closes the window
                    }
                }
            })
            .expect("spawn writer thread");
        ShellInput { tx, queued }
    }

    /// What the user typed or pasted: always queued, never blocks.
    pub fn send(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.queued.fetch_add(bytes.len(), Ordering::AcqRel);
        if self.tx.send(bytes.to_vec()).is_err() {
            self.queued.fetch_sub(bytes.len(), Ordering::AcqRel);
        }
    }

    /// An answer the emulator owes the shell. Returns `false` when dropped because the shell
    /// has stopped reading its input.
    pub fn reply(&self, bytes: &[u8]) -> bool {
        if self.queued.load(Ordering::Acquire) >= REPLY_BACKLOG {
            return false;
        }
        self.send(bytes);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A shell that never reads its input: every write blocks until the test ends.
    struct Stuck(mpsc::Receiver<()>);
    impl Write for Stuck {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_stuck_shell_blocks_nobody_and_replies_are_capped() {
        let (_hold, rx) = mpsc::channel();
        let input = ShellInput::spawn(Box::new(Stuck(rx)));
        let t0 = Instant::now();
        input.send(&vec![b'x'; 1024 * 1024]); // a 1 MiB paste
        let query_reply = b"\x1b[1;1R";
        let mut accepted = 0;
        for _ in 0..100_000 {
            accepted += input.reply(query_reply) as usize;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "callers must never block"
        );
        assert_eq!(
            accepted, 0,
            "backlog already above the cap: every reply dropped"
        );
    }

    #[test]
    fn bytes_reach_a_reading_shell_in_order() {
        #[derive(Clone)]
        struct Sink(Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let sink = Sink(Default::default());
        let input = ShellInput::spawn(Box::new(sink.clone()));
        input.send(b"ab");
        assert!(input.reply(b"c"));
        input.send(b"d");
        let t0 = Instant::now();
        while sink.0.lock().unwrap().len() < 4 && t0.elapsed() < Duration::from_secs(2) {
            std::thread::yield_now();
        }
        assert_eq!(&*sink.0.lock().unwrap(), b"abcd");
    }
}
