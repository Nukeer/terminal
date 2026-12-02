# ADR 0002 — Rust application with wgpu rendering and winit windowing, on Windows, Linux and macOS

- **Status**: Accepted · **Date**: 2026-12-01
- **Cycle**: 001 · **Decider**: human (Product Steward), in chat on 2026-12-01

## Context

The human chose three target platforms (Windows, Linux, macOS). The latency-critical path
must be ours (ADR 0001) and must not fork into three codebases. Evidence: research §4–§5.

## Decision

1. The application is written in Rust, as a Cargo workspace cut by the contracts of cycle 001.
2. Rendering uses `wgpu` (Direct3D 12 / Metal / Vulkan) with an in-house glyph atlas and
   instanced drawing; it sits behind the `Renderer` type of `contracts/render.md`.
3. Windowing and input use `winit`. Glyph rasterization sits behind `GlyphRasterizer`, with
   `swash` as the only implementation in cycle 001.
4. The PTY layer is in-house: ConPTY on Windows, `openpty` on Unix.

## Alternatives considered

- **Native renderer per OS (Direct3D 11 + DirectWrite, Metal + CoreText, OpenGL/Vulkan)**:
  lowest overhead per platform — three renderers to maintain; kept as a per-platform escape
  hatch behind `Renderer` if measurement demands it.
- **C++ or Zig application**: same language as the core (Zig) or as Windows Terminal (C++) —
  loses Rust's memory safety and ecosystem (`wgpu`, `winit`) for no measured gain.
- **Webview UI**: discarded for the same reason as in ADR 0001.

## Consequences

- (+) One renderer and one event loop on three platforms.
- (+) Memory safety on everything we write, including the thread boundary with the core.
- (−) `wgpu` is an abstraction layer between us and the GPU (Graphics Processing Unit); its
  cost on Windows is unknown until measured.
- (−) `swash` text may look different from native rasterizers; native ones are deferred (YAGNI).

## Record

`specs/001-primeiro-ciclo/plan.md`, `contracts/render.md`, `contracts/pty.md`.
