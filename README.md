# term

A terminal emulator built for speed, on Windows, Linux and macOS. It parses terminal output
with **libghostty-vt** (the core of the Ghostty terminal) and draws with the GPU (Graphics
Processing Unit) through **wgpu**. The rest is a small Rust application around those two.

Status: **cycle 001, the walking skeleton**: one window, one shell, the whole path working
end to end. Tabs, splits, images and ligatures come in later cycles
([spec](specs/001-primeiro-ciclo/spec.md)).

![The terminal running PowerShell with styled text](docs/journeys/img/001/03-text-styles.png)

## Build

You need:

- **Rust** stable (edition 2024; tested with 1.100). On Windows, the MSVC (Microsoft Visual
  C++) build tools.
- **Zig 0.17.0**, used once to build libghostty-vt from source. On Windows it targets the MSVC
  ABI (Application Binary Interface) so it links statically. Put `zig` on `PATH` or set `ZIG`.
- **Bash and Python 3** for the scripts. Git Bash is enough on Windows.

```bash
scripts/fetch-libghostty.sh     # download (pinned SHA-256) and build libghostty-vt 1.0.2
cargo build --release           # target/release/term
cargo test --workspace          # GPU tests need an adapter; TERM_SKIP_GPU_TESTS=1 skips them
```

On Windows, run `cargo` from PowerShell or `cmd`, not from Git Bash. Git Bash's
`/usr/bin/link` shadows the MSVC linker.

## Use

| | |
|---|---|
| Copy / paste | Ctrl+Shift+C / Ctrl+Shift+V (Cmd+C / Cmd+V on macOS); also Shift+Insert or right-click to paste |
| Scroll back | mouse wheel, Shift+PageUp / Shift+PageDown |
| Select | drag with the left button |
| Options | `term --config PATH` uses another config file; `term --command PROGRAM ARGS...` runs a program instead of the shell |

Configuration lives in one TOML file: `%APPDATA%\term\config.toml` on Windows,
`~/Library/Application Support/term/config.toml` on macOS, and
`$XDG_CONFIG_HOME/term/config.toml` (default `~/.config`) on Linux. It sets the font family, font size, colour scheme
and scrollback lines ([contract](specs/001-primeiro-ciclo/contracts/config.md)). If the file
has a mistake, the terminal still opens with defaults and shows what was wrong on a notice line.

## Measure

```bash
cargo run -p term-bench --release -- --out bench/report.json
scripts/check-bench.sh bench/report.json --against bench/baseline.json
```

The harness reports three things:

- **Throughput**: a 64 MiB corpus through the pseudoterminal.
- **Latency**: a key event until its frame is finished on the GPU.
- **Idle cost**: memory and CPU with nothing happening.

The format is in [`contracts/bench-report.md`](specs/001-primeiro-ciclo/contracts/bench-report.md).
The first Windows baseline (`bench/baseline.json`) shows where the time goes. Through ConPTY
(the Windows pseudoconsole), throughput is about 13 MiB/s and latency about 15.5 ms. The
emulator alone parses about 164 MiB/s, and our part of the latency is about 0.5 ms.

## How it is organised

| Crate | Job |
|---|---|
| `crates/vt-sys`, `crates/vt` | libghostty-vt bindings and their safe wrapper |
| `crates/pty` | pseudoterminals: ConPTY on Windows, `openpty` on Unix |
| `crates/render` | wgpu renderer, glyph atlas, box drawing by code |
| `crates/config` | the TOML (Tom's Obvious Minimal Language) config file |
| `app` | the `term` binary: window, input, clipboard |
| `bench` | the `term-bench` binary |

The decisions behind it are in [`docs/adr/`](docs/adr/), as ADRs (Architecture Decision
Records). The user journey with screenshots generated from the real build is in
[`docs/journeys/001-open-and-type.md`](docs/journeys/001-open-and-type.md); regenerate them
with `scripts/screenshots.sh`.

This project follows the Maestro method: spec → plan → tasks → implementation → review →
human gate. See `CLAUDE.md` and `docs/governance/`.
