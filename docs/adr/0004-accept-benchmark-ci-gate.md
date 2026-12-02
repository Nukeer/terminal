# ADR 0004 — Acceptance of the benchmark CI gate proposed in ADR 0003

- **Status**: Accepted · **Date**: 2026-12-01
- **Cycle**: 001 · **Decider**: human (Product Steward), approved with plan 001 in chat on 2026-12-01

## Context

ADR 0003 was committed as *Proposed*, pending the human approval of plan 001. The human
approved the plan. A committed ADR body is immutable (its status line included, enforced by
a guard), so the acceptance is recorded here instead of editing ADR 0003.

## Decision

We accept ADR 0003 as written: `term-bench` runs on Windows, Linux and macOS in CI
(Continuous Integration); cycle 001 commits `bench/baseline.json`; from cycle 002 on, a
regression above **10 %** on any metric fails CI.

## Alternatives considered

- **Edit ADR 0003's status line**: simplest — refused by the immutability guard, and it would
  erase when the decision changed state.
- **Leave ADR 0003 as Proposed with no follow-up**: the gate would be implemented without a
  recorded decision.

## Consequences

- (+) The approval is dated and traceable.
- (−) Reading ADR 0003 alone shows *Proposed*; the index points readers here. Method friction
  to raise in the cycle retrospective: committing a *Proposed* ADR forces a second ADR to accept it.

## Record

`docs/adr/0003-benchmark-as-ci-gate.md`, `specs/001-primeiro-ciclo/plan.md`.
