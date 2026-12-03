# Plan 001 — Performance-first terminal emulator: walking skeleton

- **Spec**: `spec.md` (approved 2026-12-01) · **Lane**: full · **Date**: 2026-12-01
- **Decisions** (ADR = Architecture Decision Record): ADR 0001 (libghostty-vt core), ADR 0002 (Rust + wgpu + winit),
  ADR 0003 (benchmark as a CI, Continuous Integration, gate) — `docs/adr/`.

## Constitution Check (governance/principles.md)

| Principle | Compliance |
|---|---|
| I. Spec-driven | ✅ Every module below traces to FR1–FR9 of the approved spec; tabs, images and ligatures stay out until a new spec. |
| II. Human-governed orchestration | ✅ Platform, core and MVP cut were decided by the human in chat; the plan and the `dev → main` promotion wait for the human gate. |
| III. Reversibility / risk gates | ✅ Everything is local code on the `dev` branch; the libghostty-vt core and the renderer sit behind Rust traits, so swapping either (fallback `vte`, dedicated Direct3D 11) is a bounded change. No infra, no data, nothing irreversible. |
| IV. Test-first / verifiable DoD | ✅ T0 writes the checks first: the shell round-trip integration test and the benchmark report schema check fail before any implementation exists. |
| V. Context economy / boundary | ✅ Cargo workspace cut along the boundaries of `contracts/` (vt, pty, render, config, app, bench); each task touches one crate. |
| VI. Living artifacts | ✅ Journey doc with scripted screenshots, ADRs and `CHANGELOG.md` land in the same pull request as the code; benchmark baseline is a committed, CI-read file. |
| VII. Light governance / YAGNI | ⚠️ Native glyph rasterizers per OS (research §5) are deferred: the skeleton uses one cross-platform rasterizer (`swash`) behind the `GlyphRasterizer` trait. Native ones enter only if the visual check shows a quality gap. No other speculative layer. |
| VIII. Intelligible communication | ✅ Acronyms expanded at first use in this plan, the ADRs and the contracts. |

**Verdict: No violations.** The ⚠️ in VII is a scope cut, not a breach.

## Artifacts of this cycle (declare all five — silence is not a decision)

<!-- Read by scripts/check-conformance.sh. Declaring =yes means the file MUST exist here.
     What each one is for: docs/governance/artifacts.md -->

| Artifact | Declaration | Why |
|---|---|---|
| `research.md` | `ART:research=yes` | escolha de pilha (núcleo VT, renderizador, ConPTY) é a incógnita técnica que precede o plano |
| `data-model.md` | `ART:data-model=no` | no persisted entities; the only in-memory model (grid) is owned by libghostty-vt and exposed through `contracts/vt.md` |
| `contracts/` | `ART:contracts=yes` | five crates meet at traits (Pty, Vt, Renderer, GlyphRasterizer) plus two file formats (config, bench report); the contracts make parallel tasks safe |
| `checklist.md` | `ART:checklist=no` | the spec's acceptance criteria are already machine-checkable; a second checklist would duplicate them |
| `ux-design.md` | `ART:ux-design=yes` | the cycle opens the first window: a screen exists, so semantic roles come before components |

## Domain model

<!-- Added at the cycle 001 retrospective (2026-12-02): the template section was missing when
     this plan was written; the declarations describe what was built, not a new decision. -->

| Decision | Declaration | Why |
|---|---|---|
| Aggregate root | `DOM:aggregate=Terminal` | `term_vt::Terminal` owns grid, cursor, modes and scrollback; every change goes through `feed`, `resize`, `scroll` (contracts/vt.md) |
| Where the invariants live | `DOM:invariants=domain` | screen rules live in libghostty-vt behind the aggregate; the two sanitisers (paste filter, title cleaning in `app/src/input.rs`) are input checks at the boundary, not screen invariants |
| Ubiquitous language | `DOM:glossary=none` | the terms (pseudoterminal, damage, scrollback, bracketed paste) are the standard terminal vocabulary, expanded where first used |
| Ports and adapters | `DOM:ports=changed` | new ports `Pty` (ConPty, UnixPty), `Vt`, `Renderer`, `GlyphRasterizer` (SwashRasterizer) — contracts/ |

## How

### Architecture

```
 winit event loop (main thread)                       PTY reader thread
 ──────────────────────────────                       ─────────────────
 key/mouse/resize ──encode──► Pty::write ──► shell ──► Pty::read (blocking)
                                                            │ bytes
                                                            ▼
                                                  Vt::feed (libghostty-vt)
                                                            │ marks dirty, wakes loop
 RedrawRequested ◄────────── EventLoopProxy::send_event ◄───┘
      │
      ▼
 Vt::snapshot (dirty rows only) ──► Renderer::draw ──► wgpu present
```

- **One writer for terminal state**: the VT state lives behind a `Mutex` held only for
  `feed` (reader thread) and `snapshot` (render). The snapshot copies dirty rows into a
  render-owned buffer so the lock is never held during GPU work — the lock contention that
  slowed AtlasEngine's prototype (research §4).
- **Frame pacing**: render on demand (wake on output or input), not on a fixed timer;
  coalesce bursts so at most one frame per display refresh is produced. `PresentMode::Mailbox`
  where available, `Fifo` otherwise.
- **Glyph atlas**: one atlas per font size shared by the whole process; key = (glyph id,
  style), lookups through a hash map pre-sized for ASCII; box-drawing and block characters
  generated procedurally (pixel-exact, FR5).
- **One draw call per frame**: instanced quads — one instance per non-empty cell
  (background pass + glyph pass).

### Workspace layout

| Crate | Responsibility | Contract |
|---|---|---|
| `crates/vt-sys` | raw FFI (Foreign Function Interface) to libghostty-vt; build script fetches the pinned release or builds it with Zig | `contracts/vt.md` |
| `crates/vt` | safe wrapper: `Terminal`, `feed`, `resize`, `snapshot`, key encoding | `contracts/vt.md` |
| `crates/pty` | `Pty` trait; `ConPty` (Windows), `UnixPty` (`openpty` + `fork`/`exec`) | `contracts/pty.md` |
| `crates/render` | `Renderer` over wgpu; `GlyphRasterizer` trait, `swash` implementation; atlas | `contracts/render.md` |
| `crates/config` | load/validate the TOML (Tom's Obvious Minimal Language) config file; defaults | `contracts/config.md` |
| `app` | binary `term`: winit loop, input encoding, clipboard, wiring | — |
| `bench` | binary `term-bench`: throughput and latency harness, writes `bench/report.json` | `contracts/bench-report.md` |

### Dependencies (pinned in `Cargo.lock`)

`wgpu`, `winit`, `swash`, `arboard` (clipboard), `serde` + `toml`, `windows` (ConPTY),
`rustix` (Unix PTY). libghostty-vt pinned to the 1.0.x line by version and checksum.

### Risks

1. **libghostty-vt on Windows is untested by its own demo** (research §6). T1 is a spike that
   builds and links it on all three OSes in CI before anything else depends on it. If the
   Windows build fails and cannot be fixed within the cycle appetite, the fallback in ADR 0001
   (`vte` behind the same `contracts/vt.md`) is activated — that is a new ADR, not an edit.
2. **wgpu overhead on Windows** (ADR 0002): measured by the harness; a dedicated Direct3D 11
   renderer is a later-cycle option behind `Renderer`.
3. **Latency measurement scope**: the harness measures key event → frame presented inside
   the process. It does not see compositor or display latency; external measurement
   (high-speed camera / Typometer-style tools) is out of scope and stated in the report.

## Verification (DoD)

| Command | Expected |
|---|---|
| `cargo build --release --workspace` (CI matrix: windows-latest, ubuntu-latest, macos-latest) | exit 0 on all three |
| `cargo test --workspace` (same matrix) | exit 0; includes `pty_roundtrip` (`echo maestro-ok` appears in the grid) |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo run -p bench --release -- --out bench/report.json` | file exists; `scripts/check-bench.sh` validates keys `throughput_mbps`, `latency_p50_ms`, `latency_p99_ms`, `idle_rss_mb`, `idle_cpu_pct` per OS |
| `scripts/check-bench.sh --against bench/baseline.json` | cycle 1: writes baseline; from cycle 2 fails on > 10 % regression (ADR 0003) |
| `scripts/screenshots.sh` | one PNG per OS under `docs/journeys/img/001-*` |
| `scripts/check-conformance.sh 001` | green |
