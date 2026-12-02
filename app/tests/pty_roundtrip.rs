//! Acceptance test of spec 001: shell → pty → libghostty-vt round trip.
//! Written first (T0); it must fail until T2 + T3 land, and pass after.
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use term_pty::{Pty, PtySize};
use term_vt::Terminal;

#[test]
fn shell_echo_appears_in_grid() {
    let size = PtySize { cols: 80, rows: 24 };
    let pty = Pty::spawn(None, size).expect("spawn default shell");
    let mut term = Terminal::new(size.cols, size.rows, 1000).expect("terminal");

    let mut reader = pty.reader().expect("reader");
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut writer = pty.writer().expect("writer");
    writer
        .write_all(b"echo maestro-ok\r")
        .expect("write command");
    writer.flush().ok();

    // The typed command line also contains "maestro-ok"; require it on a line of its own
    // (the command's output), not only inside "echo maestro-ok".
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(100)) {
            term.feed(&chunk);
        }
        if term.screen_text().lines().any(|l| l.trim() == "maestro-ok") {
            return;
        }
    }
    panic!(
        "'maestro-ok' never appeared as output; screen was:\n{}",
        term.screen_text()
    );
}
