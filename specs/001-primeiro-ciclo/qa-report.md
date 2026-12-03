# QA report 001 — Performance-first terminal emulator: walking skeleton

- **Date**: 2026-12-02, updated 2026-12-03 · **Lane**: full · **Verdict**: green on Windows,
  Linux and macOS in CI (Continuous Integration; last run 47000975446), review
  approve-with-fixes (fixes applied), security pass with follow-ups, live checks passed by
  the human (2026-12-03). Conformance is red only on the minimum-cycle floors
  (`achado-001-pisos-conformidade`) and the TAIL:gate line, which the human closes.

## Fitness functions (DoD, Definition of Done)
Run on Windows 11, Rust 1.100.1 (MSVC), 2026-12-02, after the review fixes (see the commit that adds this report's TAIL evidence).

| Check | Expected | Result |
|---|---|---|
| `cargo fmt --all -- --check` | exit 0 | ✅ exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 | ✅ exit 0 |
| `cargo build --release --workspace` | exit 0 on the three OSes | ✅ Windows, Linux, macOS (CI runs 46982645727 and 47000975446) |
| `cargo test --workspace` | exit 0, includes `pty_roundtrip` | ✅ Windows: 63 tests (vt-sys 2, vt 15, pty 5, config 4, render 12, app 19 + `pty_roundtrip` 1, bench 5) · ✅ Linux, macOS in CI runs 46982645727 and 47000975446 (render tests on llvmpipe/Vulkan and Metal) |
| `cargo run -p term-bench --release -- --out bench/report.json` then `scripts/check-bench.sh` | the 5 keys present and numeric | ✅ Windows (`bench/baseline.json`) · ✅ Linux, macOS, Windows runners in CI (schema check) |
| `scripts/check-bench.sh bench/report.json --against bench/baseline.json` | cycle 1 writes the baseline | ✅ `bench/baseline.json` (Windows dev machine), `bench/baseline-ci-linux.json`, `bench/baseline-ci-macos.json` (CI run 46995305245) — T7 |
| `scripts/screenshots.sh` | journey screenshots from the real build | ✅ Windows, 4 scenes · ✅ Linux, macOS, 4 scenes each, in CI run 47000975446 |
| `scripts/check-conformance.sh 001` | green | ⚠️ red with the default floors (`achado-001-pisos-conformidade`: floors 42–67 come from the Maestro repository's history). With every `MAESTRO_MIN_CYCLE_*` floor at 1: red only on TAIL:gate. Promotion needs the human's explicit waiver of this row |

## Closing tail — the evidence
<!-- One entry per non-n/a TAIL token. What was OBSERVED, never the intention restated. -->
- TAIL:review — `review` agent, fresh context, read-only over `git diff 5a58132..HEAD`
  (2026-12-02). Verdict **approve-with-fixes**, no blocker. What was done with each finding:
  - Paste or replies could deadlock the window on the shared writer lock (major) → **fixed**:
    `app/src/shell_input.rs`, a writer thread owns the shell's input; test
    `a_stuck_shell_blocks_nobody_and_replies_are_capped` (1 MiB paste + 100k replies to a
    shell that never reads: nobody blocks). Mutation: cap disabled → test failed
    (`left: 100000, right: 0`); restored, green.
  - Selection highlight left behind after a resize that keeps the grid size (minor) →
    **fixed** (`set_selection(None)`).
  - Notice dismissal relies on `invalidate` forcing a full snapshot (minor, unproven) →
    **test added**, `invalidate_makes_the_next_snapshot_full`, green: the behaviour holds.
  - Idle metric measured after the corpus was generated; latency wording said "presented"
    (major) → idle now measured first; contract wording amended to what is measured (GPU
    frame finished offscreen, no present).
  - Unix pty: slave fd not close-on-exec; Drop sent SIGKILL to the shell only (minor) →
    **fixed** (close-on-exec on both ends; SIGHUP to the process group, then kill). Not run:
    no Linux/macOS machine yet.
  - `fetch-libghostty.sh` on macOS: `sha256sum` missing, empty array under `set -u` in bash
    3.2 → **fixed** (`shasum` fallback, `${arr[@]+...}`); Windows path re-run, green.
  - Exit code not shown on a non-zero exit (`contracts/pty.md`) → **fixed**: notice for 1 s;
    observed `term --command cmd.exe /c "exit 3"` exits 3 after ~1 s longer than exit 0.
  - Unknown font family fell back silently (FR8) → **fixed**: notice line names it.
  - "Every function reachable by keyboard" was ticked but selection is mouse-only →
    `ux-design.md` unticked with the gap stated.
  - T7 ticked while the baseline is Windows-only → **unticked**.
  - Linux link may need a C++ runtime (`vt-sys/build.rs`); macOS CI may lack a Metal adapter
    → open, only a CI run can answer; recorded under the pending gate.
  - **Delta review, 2026-12-03**: `review` agent, fresh context, read-only over
    `git diff 9717ac5..24db92e` (everything after the review fixes: CI, `build.rs`, `openpty`,
    font fallback, bench scheduling, scripts, docs). Verdict **approve-with-fixes**, no code
    bug. (1) Out-of-date claims in this report about T7/T8 → **fixed** (header, DoD rows,
    FR1, FR9, Pending gate). (2) Two failed CI runs missing from the log → **added**. (3) No
    test for the new font fallback chain → **test added**,
    `font_fallback_reports_only_a_missing_named_family`; mutation: missing-family report
    disabled → failed (`left: None, right: Some("No Such Family 7c1e")`); restored, green.
    (4) No automated guard for the bench scheduling fix (checked by hand with a 60 ms sleep)
    → **open**, cycle 002, under the retrospective's proposed degradation rule.
- TAIL:security — `security` agent, read-only, same diff (2026-12-02). No secrets found
  (regex scan; gitleaks/trufflehog not installed). FFI (Foreign Function Interface) layouts and constants checked against
  the C headers: all match. Verdict **pass with follow-ups**; risk class local and
  reversible (one desktop process, no network, no privilege boundary).
  - Query flood (`cat` of 100k `ESC[6n`) could hang the window (medium) → **fixed** with the
    writer thread above; replies are dropped while 64 KiB are already queued.
  - Paste injection (medium) → **partly fixed**: control bytes other than tab/CR removed in
    both modes (test `paste_drops_control_bytes_in_both_modes`). **Open**: a multi-line
    paste into a shell without bracketed paste still runs each line; a confirmation prompt
    is a cycle 2 item, to be done before any public release.
  - `pwsh.exe` resolved by bare name → current-directory planting (low) → **fixed**: absolute
    path from PATH, relative PATH entries ignored.
  - Window title not sanitised (low) → **fixed**: `clean_title` drops controls and bidi
    overrides, caps at 256 (test `titles_lose_controls_and_bidi_overrides`).
  - Unix fd leak (low) → **fixed** (see review).
  - Scrollback setting effectively ignored: the library's default 10,000-byte cap won (info,
    a correctness bug) → **fixed**: byte cap lifted so the line limit governs; test
    `deep_scrollback_follows_the_line_limit_not_a_byte_cap` (20,000 lines, scroll 19,000).
    Mutation: the 10,000-byte cap put back → test failed (`saw "L18909..."`); restored, green.
  - CI actions pinned by tag, not SHA; restored CI cache linked without re-verifying (low)
    → **open**, cycle 2 (CI has not run yet; pin once the workflow is known to work).
- TAIL:mutation — every gate created in this cycle was broken on purpose and seen refusing
  (the review-fix mutations are listed under TAIL:review and TAIL:security):
  - `check-bench.sh`, required key removed → `✗ throughput_mbps missing or not a non-negative number`, exit 1 (T0).
  - `check-bench.sh --against`, throughput −20 % → `✗ regression above 10 % in: throughput_mbps`, exit 1 (T0).
  - `check-bench.sh --against`, `latency_p99_ms` +25 % → `✗ latency_p99_ms: 18.612 -> 23.265 (+25.0 %)`, `✗ regression above 10 %`, exit 1 (T7).
  - `check-bench.sh`, diagnostic key set to `"fast"` → `✗ latency_pipeline_p50_ms present but not a non-negative number`, exit 1 (T7).
  - `pty_roundtrip`, expected string changed to `maestro-NOPE` → test failed after 15 s; restored, green (T2+T3). It never ran failing as a T0 stub, because Smart App Control blocked binaries then (tasks.md T0).
  - Render test with the background pass disabled (`if false`) → `known_grid_renders_expected_pixels` failed with `cell 0 background`; restored, `git diff` clean, green (T5).
  - `check-bench.sh --against`, idle CPU 0.31 → 3.0 % (above the new noise floor) →
    `✗ regression above 10 % in: idle_cpu_pct`, exit 1.
  - Corpus checksum gate: with the placeholder `0x0`, `full_corpus_matches_the_committed_checksum` failed (`left: 4725145314513656248, right: 0`) before the real value was committed (T7).
- TAIL:gate — 2026-12-03, human gate **approved**: "Waive and promote".
  - Live checks by the human on Windows (typing, drag-resize, wheel and Shift+PageUp, select,
    Ctrl+Shift+C, Ctrl+Shift+V): "funcionou".
  - Guardian (`process-guardian` agent, fresh context): **PASS-WITH-CONDITIONS**. C1 live
    check recorded, T6 ticked · C2 report brought up to date, H10 retracted · C3 first-frame
    target unticked in `ux-design.md` · C4 delta review `9717ac5..24db92e`, approve-with-fixes,
    fixes applied (see TAIL:review) · C5 visibility approvals quoted under "Repository
    visibility" · C6 **waived by the human**: `plan.md`'s "`check-conformance.sh 001` green"
    is accepted red on the default minimum-cycle floors (`achado-001-pisos-conformidade`);
    with every floor at 1 it is green · C7 acronyms expanded.
  - CI green on the three OSes (last run 47000975446). Promotion: `scripts/promote-main.sh`,
    which records `gate-main-<sha>` in `docs/records/decisoes.jsonl`.

## CI (Continuous Integration) runs
- 2026-12-02, run 46973675608 on `dev` (repository made public for the run, private again
  right after: as a private repository the jobs never left the queue, most likely a
  billing/minutes limit on the account):
  - **windows-latest: success**: fetch + Zig build of libghostty-vt, fmt, release build,
    clippy, all tests (GPU tests on the runner's adapter), benchmark and schema check.
  - **ubuntu-latest, macos-latest: failure at `Fetch libghostty-vt`**: `Permission denied`.
    The scripts were committed from Windows without the executable bit (100644). Fixed in
    `da252e7` (100755). Linux and macOS have still not built anything; the next run is the
    first real test there.
- 2026-12-02, run 46977571135 on `ddbb296`: ubuntu failed at Test (no monospace font the
  renderer could find: fontdb's generic family means "Courier New"); macos failed at Build
  (`openpty` takes `*mut` termios/winsize there). Fixed in `16374b1` (known-family list,
  then any monospaced face; mutable pointers).
- 2026-12-02, run 46980576193 on `16374b1`: ubuntu failed at clippy (`unnecessary_mut_passed` on
  `openpty`'s winsize); macos failed only the `term-vt-sys` test: `dyld: Library not loaded:
  @rpath/libghostty-vt.1.dylib` — ld64 picked the shared library next to the static archive.
  Fixed in `c0bbc9a` (raw pointer; link from a directory holding the `.a` alone).
- 2026-12-02, **run 46982645727 on `c0bbc9a`: success on all three OSes** (fetch + Zig build,
  fmt, release build, clippy, tests, benchmark, schema check). Repository made private again
  right after. Bench reports from the runners (artifacts; shared virtual machines, so not
  yet baselines):

  | Runner | Through pty MiB/s | Latency p50 / p99 ms | Emulator alone MiB/s | Idle RSS (resident set size) MiB | Idle CPU % | GPU (graphics processor) |
  |---|---|---|---|---|---|---|
  | ubuntu | 52.2 | 0.69 / 0.99 | 153.9 | 115.4 | 0.03 | llvmpipe (software Vulkan) |
  | macos | 61.3 | 1.27 / 2.27 | 162.3 | 389.7 (peak) | 0.01 | Metal, paravirtual |
  | windows | 3.9 | 17.1 / 28.2 | 1.0 | 62.7 | 0.00 | Basic Render Driver (software DX12) |

  Reading: on Unix the pty is not the bottleneck (p50 under 1.3 ms end to end), which backs
  the ConPTY diagnosis of T7. The Windows runner's 1.0 MiB/s "emulator alone" is far from the
  dev machine's 164 MiB/s. macOS RSS is the process peak (getrusage), not comparable.
- 2026-12-02, cause of the Windows-runner figure — a **bench bug**, not the emulator. The
  runner has no GPU (software DX12, ~60 ms per frame); `vt_throughput` scheduled frames with
  `next_frame += 16.7 ms`, so once a frame overran, the schedule fell behind and a frame was
  drawn after *every* 64 KiB chunk: the number measured the renderer. Reproduced locally by
  adding a 60 ms sleep per frame: **2.0 MiB/s** (the CI symptom). With the fix
  (`next_frame = now + 16.7 ms`, as the app never catches up on missed frames), the same
  simulated slow GPU gives **26.4 MiB/s**, the remainder being the honest cost of 60 ms
  frames. Dev machine without the simulation: 142 MiB/s, and `check-bench.sh --against
  bench/baseline.json` green. **Confirmed in CI**: run 46995305245 on `2cc107d`, green on the
  three OSes; Windows runner emulator-only **1.0 → 23.0 MiB/s** (simulation predicted 26.4);
  ubuntu 152.0, macos 156.2, unchanged. Also:
  the pty throughput on that runner (3.9 MiB/s) is also bounded by those frames, so
  software-GPU runners are not fit as performance baselines.
- 2026-12-03, run 46999605548 on `89c7c76`: ubuntu failed at the new Screenshots step
  (`Library libxkbcommon-x11.so could not be loaded` under Xvfb); macos produced its four
  scenes, with bash 3.2's three-line zsh notice on top. Fixed in `47ddaa6`.
- 2026-12-03, **run 47000975446 on `47ddaa6`: success on all three OSes**, including the
  screenshots on Linux (Xvfb, software Vulkan) and macOS (Metal) — T8.

## Retrospective (prepared 2026-12-02, for the human to confirm)
Material from `scripts/retro.sh` and `scripts/check-retro.sh`, plus this cycle's history.

1. **What repeated** (a mistake fixed more than once):
   - Linux and macOS were first built at the **end** of the cycle. CI had no remote until
     then, so four rounds of fixes followed one another: scripts without the executable
     bit, missing monospace font, `openpty` pointer types, the shared library chosen over
     the static one. Each could have surfaced at T0. *Proposed rule*: a cycle that targets
     several operating systems pushes to CI from T0. Code written for an OS no runner has
     built does not count as done.
   - The benchmark measured the wrong thing three times: latency waited on cursor movement,
     idle was taken after the corpus, and frames caught up after a slow one. Each was found
     by a reviewer or by a degraded run, never by the harness itself. *Proposed rule*: every
     benchmark metric is also run once under a simulated degradation (a slow frame, a slow
     child), so its number is known to move the right way.
2. **What did not pay for itself**: nothing to prune yet. One cycle is too little evidence.
3. **Manual steps repeated identically**: downloading the CI artifacts and copying numbers
   into this report (three times). This is a script candidate if it repeats in cycle 002.

Findings recorded in `docs/records/decisoes.jsonl`:
- `achado-001-retro-encoding`, **fixed here**. On Windows, `check-retro.sh` crashed
  (`UnicodeEncodeError` writing the ✓/✗ marks to a pipe), and the session hook then
  reported "retrospective debt: DUE" with no reason. `PYTHONIOENCODING=utf-8` was added.
  Now `check-retro.sh` exits 0 and the hook says "under control".
- `achado-001-pisos-conformidade`, **open**. The minimum-cycle floors of
  `check-conformance.sh` (42, 45, 55, 61, 67) are numbers from the Maestro repository's
  own history. In a fresh repository at cycle 001 they turn the check red with no real gap.
  With every floor set to 1, cycle 001 passes everything except TAIL:gate, which the
  human closes. The domain-model declaration was added to `plan.md` to get there. The
  fix belongs upstream, in Maestro.
- `achado-001-gate-ci-ruido`, **open, for cycle 002**. The 10 % CI gate fails on noise
  between two runs on shared runners (T7 note). ADR 0004 needs a successor.

### Repository visibility (an outward-facing action)
The repository was made public so CI could run on the free tier. Every change of visibility
was asked for by the human in chat (2026-12-02): "coloque o repo como publico, rode o actions
e prive-o novamente"; then "deixar o repo publico, e apos funcionar tudo deixamos privado";
then "rode as run somente no free ate terminarmos tudo". Since then the repository stays
public until the human says the work is finished.

## Requirement coverage
- FR1 (window running the default shell): ✅ Windows, observed in a live window and in screenshot 01 · ✅ Unix pty spawn in CI · ✅ the real window opens and renders the shell on Linux (Xvfb) and macOS, screenshots 01–04 from CI run 47000975446 · ⚠️ no live input on Unix (human check was on Windows).
- FR2 (output → libghostty-vt → GPU): ✅ `pty_roundtrip`, render headless test, screenshots 02–03.
- FR3 (key encoding): ✅ vt encoder tests (arrows by cursor-key mode, Ctrl+C) and app key-mapping tests. ✅ Typing in the live window checked by the human on Windows, 2026-12-03 (no machine check: keystroke injection types into whatever window has focus).
- FR4 (resize): ✅ vt `resize_reports_full_damage`, pty resize test; ✅ live drag-resize checked by the human on Windows, 2026-12-03.
- FR5 (styles, wide characters, box drawing): ✅ vt and render tests, screenshot 03 on three OSes; box drawing is procedural and fills the cell (`boxdraw.rs`), so arms meet the cell edges (journey H10, retracted). ⚠️ Combining marks and colour emoji are known gaps (CHANGELOG).
- FR6 (scrollback, wheel): ✅ vt scrollback test; wheel and Shift+PageUp wired. ✅ wheel and Shift+PageUp checked by the human in the live window, 2026-12-03 (journey H3).
- FR7 (clipboard, bracketed paste): ✅ paste tests (ESC stripped inside the bracket), selection-text tests. ✅ select, copy (Ctrl+Shift+C) and paste (Ctrl+Shift+V) checked by the human in the live window, 2026-12-03.
- FR8 (config with visible warning): ✅ config table tests, notice tests, screenshot 04 (two defects found and fixed there).
- FR9 (benchmark harness): ✅ Windows report and baseline · ✅ reports from CI on three OSes and per-OS baselines (T7).

## Pending gate
- dev → main promotion approved by the human on 2026-12-03. Done: CI green on the three OSes (last run
  47000975446), per-OS baselines (T7), Linux/macOS screenshots (T8), the Windows-runner bench
  anomaly (a bench bug, fixed), live checks (2026-12-03, human: "funcionou"). Guardian
  verdict 2026-12-03: PASS-WITH-CONDITIONS; the conditions and what was done with them are
  under TAIL:gate. The human waived the conformance row and approved the promotion
  (2026-12-03).
