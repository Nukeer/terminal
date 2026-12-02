# ADR 0001 — libghostty-vt as the terminal emulation core

- **Status**: Accepted · **Date**: 2026-12-01
- **Cycle**: 001 · **Decider**: human (Product Steward), in chat on 2026-12-01

## Context

Writing a terminal "from scratch" splits into two very different jobs: VT (Virtual Terminal)
emulation correctness — escape sequences, Unicode graphemes, reflow, keyboard protocols —
and the latency-critical path (input, frame pacing, rendering). The first is the largest and
most edge-case-heavy; the second is where a new terminal can actually beat existing ones.
libghostty-vt 1.0 (2026-11-06) ships Ghostty's core as a C library with a stable C ABI
(Application Binary Interface), MIT license and a SIMD (Single Instruction, Multiple Data)
parser, reportedly adopted by JetBrains IDEs and Neovim. Evidence: `specs/001-primeiro-ciclo/research.md` §3.A.

## Decision

1. We adopt libghostty-vt (1.0.x line, pinned) as the VT emulation core, called from Rust
   through FFI (Foreign Function Interface) in `crates/vt-sys`, wrapped by `crates/vt`.
2. Everything else — PTY (pseudoterminal), input, frame loop, rendering — is written in-house.
3. The core sits behind `contracts/vt.md`; the fallback is the Rust `vte` parser behind the
   same contract.

## Alternatives considered

- **In-house parser in Rust (`vte` + own grid)**: full control, one language — but the
  emulation is the dominant cost of the project and would delay the performance work.
- **xterm.js in a webview**: rich and mature — discarded: browser runtime and IPC
  (Inter-Process Communication) add latency against the main goal.
- **Fork an existing terminal**: contradicts "from scratch" and inherits its architecture.
- **Do nothing (use an existing terminal)**: no terminal publishes reproducible latency
  numbers on Windows; the need stays unmet.

## Consequences

- (+) Mature, widely used emulation from day one; effort goes to latency and rendering.
- (+) Stable ABI lets us upgrade the core without touching the app.
- (−) The Zig toolchain enters the build (or a prebuilt binary must be fetched and verified).
- (−) Windows support is untested by the library's own demo — we carry that validation (T1 spike).
- (−) An external dependency owns the grid model; features it lacks wait for upstream or a patch.

## Record

`specs/001-primeiro-ciclo/{research,spec,plan}.md`, `contracts/vt.md`; crates `vt-sys`, `vt`.
