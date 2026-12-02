# Contract — `pty` (pseudoterminal)

```rust
pub trait Pty: Send {
    /// Spawn `cmd` (default: user's shell) attached to a new pseudoterminal.
    fn spawn(cmd: Option<&CommandSpec>, size: PtySize) -> Result<Self, PtyError> where Self: Sized;
    fn reader(&self) -> Box<dyn std::io::Read + Send>;  // blocking, used by the reader thread
    fn writer(&self) -> Box<dyn std::io::Write + Send>;
    fn resize(&self, size: PtySize) -> Result<(), PtyError>;
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError>;
}
```

Implementations: `ConPty` (Windows 10 1809+, `CreatePseudoConsole`), `UnixPty`
(`openpty` + `fork`/`exec`, `TIOCSWINSZ`). Default shell: `%COMSPEC%` fallback after
`pwsh.exe`/`powershell.exe` on Windows; `$SHELL`, else `/bin/sh` on Unix.
Shell exit closes the window with the exit code shown for 1 s if non-zero.
