# ADRs — terminal

Architecture Decision Records (ADRs): **immutable** decisions (a later ADR may supersede
one; its merit is never rewritten). Shape: context → decision → consequences → sources.

| ADR | Título | Status |
|---|---|---|
| 0001 | [libghostty-vt as the terminal emulation core](0001-libghostty-vt-as-vt-core.md) | Accepted |
| 0002 | [Rust application with wgpu rendering and winit windowing](0002-rust-wgpu-winit-cross-platform.md) | Accepted |
| 0003 | [Performance benchmark as a continuous-integration gate](0003-benchmark-as-ci-gate.md) — accepted by ADR 0004 | Proposed |
| 0004 | [Acceptance of the benchmark CI gate proposed in ADR 0003](0004-accept-benchmark-ci-gate.md) | Accepted |

> Machine-queryable index (append-only): `docs/records/decisoes.jsonl` — see the protocol in
> `docs/records/README.md`. This file is the human entry point; that one is the agent's.

## Numbering

Sequential, four digits, never reused. A superseded ADR keeps its number and its body: the
reversal is a **new** ADR that says what changed and why.
