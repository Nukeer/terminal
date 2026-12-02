# Tasks 001 — Performance-first terminal emulator: walking skeleton

Each task touches one crate (plan §Workspace layout) and ends with its own commit on `dev`.
`[P]` = may run in parallel with other `[P]` tasks once its dependencies are done.

## Verification first
- [ ] T0 — Cargo workspace skeleton + CI (Continuous Integration) matrix (windows/ubuntu/macos):
  build, test, clippy. Add the failing `pty_roundtrip` integration test and
  `scripts/check-bench.sh` (validates `contracts/bench-report.md`). Both must fail before T2.

## Spike (gates everything that depends on the core)
- [ ] T1 — `crates/vt-sys`: fetch/build pinned libghostty-vt 1.0.x, link on all three OSes in
  CI, one smoke test (create terminal, feed `"hi"`, read cell). If Windows fails beyond the
  appetite → stop, report, decide fallback (new ADR), do not improvise.

## Implementation
- [ ] T2 — `crates/vt`: safe wrapper per `contracts/vt.md`; contract tests (feed/snapshot,
  resize damage, key encoding). Depends on T1.
- [ ] T3 [P] — `crates/pty`: `ConPty` + `UnixPty` per `contracts/pty.md`; tests spawn, echo,
  resize, exit. Depends on T0.
- [ ] T4 [P] — `crates/config`: TOML (Tom's Obvious Minimal Language) load, defaults,
  validation, warnings per `contracts/config.md`; table-driven tests. Depends on T0.
- [ ] T5 [P] — `crates/render`: wgpu renderer, `swash` rasterizer, glyph atlas, procedural
  box-drawing, instanced draw per `contracts/render.md`; headless render test compares a
  known grid to a reference image. Depends on T0.
- [ ] T6 — `app`: winit loop, reader thread, frame pacing, input encoding, scrollback,
  selection + clipboard (bracketed paste), notice line (`ux-design.md`). Makes
  `pty_roundtrip` green. Depends on T2–T5.
- [ ] T7 — `bench`: corpus generator + checksum, throughput and latency harness, idle
  metrics; first green run committed as `bench/baseline.json`. Depends on T6.
- [ ] T8 — Living docs: `docs/journeys/001-open-and-type.md` with screenshots from
  `scripts/screenshots.sh`, `CHANGELOG.md`, README with build instructions. Depends on T6.

## Closing tail — MANDATORY, one line each, never delete
<!-- TICK ONLY WHILE WRITING THE EVIDENCE, never in advance: the box records what happened.
     Do not delete a line to say it does not apply: write `n/a: <reason>` on it.
     check-conformance.sh requires the evidence of every non-n/a step in qa-report.md. -->
- [ ] TAIL:review — independent review in fresh context, by whoever did not execute
- [ ] TAIL:security — security pass proportional to the risk class (focus: FFI boundary,
  PTY spawn/command handling, config parsing, downloaded libghostty-vt checksum)
- [ ] TAIL:mutation — every gate created or changed here, broken on purpose and seen refusing
  (`check-bench.sh` with a missing key; `pty_roundtrip` with a wrong expected string)
- [ ] TAIL:gate — DoD green -> guardian verdict -> human merge gate (not delegable)
