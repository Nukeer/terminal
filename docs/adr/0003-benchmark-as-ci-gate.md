# ADR 0003 — Performance benchmark as a continuous-integration gate

- **Status**: Proposed · **Date**: 2026-12-01
- **Cycle**: 001 · **Decider**: human (pending approval of plan 001)

## Context

The product's reason to exist is speed, and public latency numbers disagree wildly and often
lack methodology (research §1). "Fast" must be a check, not a claim (Principle IV).

## Decision

1. `term-bench` measures throughput, in-process input-to-frame latency (p50/p99), idle memory
   and idle CPU (Central Processing Unit) on all three OSes in CI (Continuous Integration),
   writing `bench/report.json` (`contracts/bench-report.md`).
2. Cycle 001 commits the first green run as `bench/baseline.json`.
3. From cycle 002 on, CI fails when any metric regresses more than **10 %** against the
   baseline; raising the baseline is an explicit, reviewed commit.

## Alternatives considered

- **Manual benchmarking before releases**: cheap — regressions land silently between releases.
- **External latency measurement (camera / Typometer)**: closer to the user's perception —
  not automatable in CI; may be added later as a periodic manual check.

## Consequences

- (+) Every change shows its performance cost; regressions are caught in the pull request.
- (−) CI runners are noisy; the 10 % threshold may produce false alarms and need tuning.
- (−) In-process latency excludes compositor and display; it is a lower bound, stated as such.

## Record

`specs/001-primeiro-ciclo/plan.md`, `contracts/bench-report.md`, `bench/`, `scripts/check-bench.sh`.
