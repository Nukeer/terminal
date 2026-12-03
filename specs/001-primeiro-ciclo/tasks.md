# Tasks 001 — Performance-first terminal emulator: walking skeleton

Each task touches one crate (plan §Workspace layout) and ends with its own commit on `dev`.
`[P]` = may run in parallel with other `[P]` tasks once its dependencies are done.

## Verification first
- [x] T0 — Cargo workspace skeleton + CI (Continuous Integration) matrix (windows/ubuntu/macos):
  build, test, clippy. Add the failing `pty_roundtrip` integration test and
  `scripts/check-bench.sh` (validates `contracts/bench-report.md`). Both must fail before T2.
  - 2026-12-02: workspace, `ci.yml`, `pty_roundtrip` and `check-bench.sh` committed. Local
    Windows: fmt, clippy `-D warnings` and tests green. `check-bench.sh` refused a missing key
    and a −20 % throughput run. **Open**: `pty_roundtrip` was never *run* failing (Smart App
    Control blocked every binary while it was a `todo!()` stub); it was broken on purpose
    after T2+T3 instead (see TAIL:mutation). CI has not run yet — no remote configured.
  - 2026-12-02 CI: run 46982645727 (commit `c0bbc9a`) green on windows, ubuntu and macos — fetch, fmt, release build,
    clippy, tests, benchmark and schema check. Ticked.

## Spike (gates everything that depends on the core)
- [x] T1 — `crates/vt-sys`: fetch/build pinned libghostty-vt 1.0.x, link on all three OSes in
  CI, one smoke test (create terminal, feed `"hi"`, read cell). If Windows fails beyond the
  appetite → stop, report, decide fallback (new ADR), do not improvise.
  - 2026-12-02 Windows: **passes**. The official prebuilt zip is GNU ABI; its static lib is
    rejected by MSVC `link.exe` (LNK1143 in `compiler_rt.obj`), and the DLL route breaks on
    cargo 1.100's per-package test directories. Resolved inside the plan's own option
    ("fetches the pinned release or builds it with Zig"): build the source tarball with Zig
    0.17.0 for `x86_64-windows-msvc`, link statically. Not an upstream-tested target (Tier 1
    is Windows gnu) — risk noted. **Open**: Linux and macOS untested until CI runs.
  - 2026-12-02 CI, run 46982645727 (commit `c0bbc9a`): builds, links and passes the smoke test on Linux and macOS. On
    macOS ld64 had picked the shared library next to the archive; `build.rs` now links from
    a directory holding `libghostty-vt.a` alone. Ticked.

## Implementation
- [x] T2 — `crates/vt`: safe wrapper per `contracts/vt.md`; contract tests (feed/snapshot,
  resize damage, key encoding). Depends on T1.
  - 2026-12-02: 11 contract tests green on Windows (damage tracking, truecolor+bold, wide
    chars, grapheme clusters, DA1 reply, cursor-key mode, Ctrl-C, bracketed paste, scrollback).
    One expectation was wrong, not the code: moving the cursor also dirties the row it left.
- [x] T3 [P] — `crates/pty`: `ConPty` + `UnixPty` per `contracts/pty.md`; tests spawn, echo,
  resize, exit. Depends on T0.
  - 2026-12-02 Windows (ConPTY): 5 tests green; `pty_roundtrip` (PowerShell → ConPTY →
    libghostty-vt) green in 0.4 s. **Open**: `UnixPty` written but untested until CI runs.
  - 2026-12-02 CI, run 46982645727 (commit `c0bbc9a`): `UnixPty` tests and `pty_roundtrip` green on Linux and macOS.
    Ticked.
- [x] T4 [P] — `crates/config`: TOML (Tom's Obvious Minimal Language) load, defaults,
  validation, warnings per `contracts/config.md`; table-driven tests. Depends on T0.
  - 2026-12-02: 4 tests (15-case table, syntax error with line number, missing file) green.
- [x] T5 [P] — `crates/render`: wgpu renderer, `swash` rasterizer, glyph atlas, procedural
  box-drawing, instanced draw per `contracts/render.md`; headless render test compares a
  known grid to a reference image. Depends on T0.
  - 2026-12-02 Windows: 10 tests green (atlas packing, procedural box/block glyphs, headless
    GPU render). The reference is checked by pixel probes against the emulator's own colours
    (exact match) instead of a stored image — a stored image would break on every font or
    rasterizer change without saying what is wrong. Mutation: dropping cell backgrounds made
    the headless test fail; restored, green. Known gaps (later cycles): combining marks beyond
    the base codepoint are not drawn; colour emoji render as coverage only; all rows are
    re-uploaded each frame (instances rebuilt only for damaged rows).
- [x] T6 — `app`: winit loop, reader thread, frame pacing, input encoding, scrollback,
  selection + clipboard (bracketed paste), notice line (`ux-design.md`). Makes
  `pty_roundtrip` green. Depends on T2–T5.
  - 2026-12-02 Windows: `term.exe` opens a window running pwsh through ConPTY, renders its
    output with the GPU renderer (screenshot checked), takes the title from OSC 2, draws the
    hollow cursor when unfocused, and exits when the window closes. 10 app tests (key mapping,
    Ctrl+C through the encoder, copy/paste chords, bracketed paste strips ESC, selection text
    with wide characters, notice line) + vt 13 + render 11 green; clippy clean.
    **Open**: typing in the live window not verified by a machine (keystroke injection was
    abandoned: it types into whatever window has focus) — human check at the gate. Known
    gaps: selection lives in viewport coordinates (cleared on scroll); mouse reporting to
    applications and focus reporting are not wired; Linux/macOS untested until CI runs.
  - 2026-12-03 human live check on Windows: typing, drag-resize, wheel and Shift+PageUp
    scroll, mouse selection, Ctrl+Shift+C copy, Ctrl+Shift+V paste — "funcionou". Linux and
    macOS: the window opens and renders in CI (screenshots, T8); no live input there. Ticked.
- [x] T7 — `bench`: corpus generator + checksum, throughput and latency harness, idle
  metrics; first green run committed as `bench/baseline.json`. Depends on T6.
  - 2026-12-02 Windows (RTX 2060, Vulkan): `term-bench` writes `bench/report.json`; the
    full run is green against `check-bench.sh`, committed as `bench/baseline.json`. Through ConPTY:
    12.9 MiB/s, latency p50 15.5 ms / p99 18.6 ms; idle 120 MiB resident, 0.3 % CPU. The
    emulator alone parses the corpus at 164 MiB/s and our pipeline's share of latency is
    p50 0.5 ms / p99 3.6 ms — ConPTY (conhost repaints at ~60 Hz) is the cost, which is the
    evidence for the passthrough spike deferred in `research.md` §2. Those diagnostic keys
    were added to `contracts/bench-report.md` (optional for the gate). The corpus is generated
    in memory, not stored as a file under `bench/corpus/` as the contract first said: the
    committed FNV-1a checksum pins it. Mutations: a non-numeric diagnostic key and a +25 % p99 were
    both refused. 5 bench tests (corpus determinism and mix, committed checksum, report keys,
    NaN written as a failing value). **Open**: CI runs the bench with a schema check only;
    the >10 % gate needs per-OS baselines from CI runners. Idle 120 MiB is mostly font
    files copied into memory (fallback faces) and the GPU driver — optimisation candidate.
  - 2026-12-02 after review: unticked. The spec asks for a baseline from the first green
    run *per OS*; only the Windows dev machine has one. Idle is now measured first (before
    the corpus exists in the process) and the baseline was re-recorded with that harness.
    The gate gained a noise floor for idle CPU (Windows counts CPU in 15.6 ms ticks = 0.31 %
    of the window; three runs of one build read 0.00 / 0.31 / 0.93 %); mutation: 3.0 % is
    still refused, and +25 % p99 is still refused.
  - 2026-12-02 per-OS baselines: `bench/baseline-ci-linux.json` and
    `bench/baseline-ci-macos.json`, from CI run 46995305245 (`2cc107d`), first green run with
    the current harness; Windows keeps `bench/baseline.json` (dev machine), because the
    Windows runner has no GPU and its frames dominate every figure. Ticked. **Finding for
    cycle 002**: the same harness on two consecutive ubuntu runs fails the 10 % gate on noise
    alone (`latency_p50_ms` +14.2 %, `latency_p99_ms` +29.1 %; the change between them did
    not touch the latency path). ADR 0004's "> 10 % fails CI from cycle 002" cannot hold on
    shared runners as written: needs a new ADR (repeat runs, wider band for sub-ms latency,
    or the gate only on a dedicated machine).
- [x] T8 — Living docs: `docs/journeys/001-open-and-type.md` with screenshots from
  `scripts/screenshots.sh`, `CHANGELOG.md`, README with build instructions. Depends on T6.
  - 2026-12-02 Windows: journey with 4 screenshots generated by `scripts/screenshots.sh`
    from the release build (`term --capture`, which renders the window's own frame to PNG
    once output is quiet), dated heuristic evaluation (same date as the screenshots),
    CHANGELOG, README. The first capture found two real defects in the notice line (message
    cut off by a long path; cursor drawn over it) — fixed, tested, recaptured. Config paths
    in the script are repo-relative so no user name lands in a committed image.
    **Open**: screenshots on Linux and macOS (the spec asks for each OS; journey finding H7);
    scrollback/selection/paste have no screenshot (H3, human check at the gate).
  - 2026-12-03 Linux and macOS: the same script runs in CI (Xvfb + software Vulkan on
    Ubuntu, Metal on macOS) and uploads the scenes; committed under `img/001/linux/` and
    `img/001/macos/` from run 47000975446. Two CI fixes on the way (`libxkbcommon-x11` for
    the window under Xvfb; macOS bash's zsh notice silenced). New findings H10 (box drawing
    sits low in the cell — retracted on 2026-12-03, a misread top edge) and H11 (the notice hides the only prompt line) for
    cycle 2. Ticked; H3 stays with the human gate.

## Closing tail — MANDATORY, one line each, never delete
<!-- TICK ONLY WHILE WRITING THE EVIDENCE, never in advance: the box records what happened.
     Do not delete a line to say it does not apply: write `n/a: <reason>` on it.
     check-conformance.sh requires the evidence of every non-n/a step in qa-report.md. -->
- [x] TAIL:review — independent review in fresh context, by whoever did not execute
- [x] TAIL:security — security pass proportional to the risk class (focus: FFI boundary,
  PTY spawn/command handling, config parsing, downloaded libghostty-vt checksum)
- [x] TAIL:mutation — every gate created or changed here, broken on purpose and seen refusing
  (`check-bench.sh` with a missing key; `pty_roundtrip` with a wrong expected string)
- [x] TAIL:gate — DoD green -> guardian verdict -> human merge gate (not delegable) — 2026-12-03,
  approved by the human with the conformance-floor waiver; evidence in `qa-report.md`
