# Changelog

All notable changes, newest first. Format: [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased] — cycle 001, walking skeleton

### Added
- `term`: one window running the default shell (ConPTY on Windows, `openpty` on Linux and
  macOS), parsed by libghostty-vt 1.0.2 and drawn by a wgpu renderer. It renders on demand,
  at most one frame per burst of output, and uses Mailbox presentation where available.
- Rendering: 24-bit colour, bold, italic, underline, strikethrough, faint, inverse; wide
  (CJK) characters and grapheme clusters. Box-drawing and block characters are drawn by code.
  The cursor is a block, and an outline when the window is unfocused.
- Input: keys go through libghostty-vt's key encoder; IME (Input Method Editor) text is
  sent as typed.
- Scrollback with mouse wheel and Shift+PageUp/PageDown. Selection with the mouse; copy and
  paste through the system clipboard, with bracketed paste that strips ESC (paste-injection
  guard).
- `config.toml` holds font family, size, colour scheme and scrollback. A value that is wrong
  falls back to its default, and a notice line says what was wrong and where.
- Window title from the shell (OSC 0/2).
- `term-bench`: throughput, latency and idle-cost harness, writing `bench/report.json`.
  `scripts/check-bench.sh` is the gate, with a 10 % regression threshold (ADR 0003, 0004).
- `scripts/fetch-libghostty.sh` builds libghostty-vt from pinned, checksum-verified sources.
- `scripts/screenshots.sh` regenerates the journey screenshots from the release build
  (`term --capture`).
- CI (Continuous Integration) matrix on Windows, Linux and macOS: format, build, clippy,
  tests, benchmark schema check.

### Fixed (cycle 001 review and security pass)
- Writes to the shell moved to their own thread; terminal replies are capped. A large paste
  or a flood of queries can no longer hang the window.
- Scrollback now honours `scrollback.lines`; the library's 10,000-byte default cap is lifted.
- Pasted text loses control characters (tab and line breaks kept) in both paste modes.
- The window title drops control and bidirectional-override characters, max 256.
- The default shell is started by absolute path (no current-directory lookup on Windows).
- A non-zero shell exit stays on screen for 1 s with its code; a missing font family is
  reported on the notice line.
- Unix: the pseudoterminal no longer leaks into the shell; closing hangs up the session.

### Known gaps
- A multi-line paste into a shell without bracketed paste runs each line (no confirmation
  prompt yet).
- Copy needs the mouse (no keyboard selection yet).
- Linux and macOS are written but not yet verified (no CI run yet).
- Combining marks beyond the base character are not drawn; colour emoji render as
  monochrome coverage.
- Selection lives in screen coordinates, so scrolling clears it. Mouse reporting to
  applications and focus reporting are not wired.
- No screen reader support yet.
