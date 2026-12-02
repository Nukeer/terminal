# Contract — `bench/report.json`

Written by `term-bench`; read by `scripts/check-bench.sh` and CI.

```json
{
  "schema": 1,
  "commit": "<git sha>",
  "os": "windows|linux|macos",
  "throughput_mbps": 0.0,
  "latency_p50_ms": 0.0,
  "latency_p99_ms": 0.0,
  "idle_rss_mb": 0.0,
  "idle_cpu_pct": 0.0,
  "vt_throughput_mbps": 0.0,
  "latency_pipeline_p50_ms": 0.0,
  "latency_pipeline_p99_ms": 0.0,
  "notes": "latency = key event to GPU frame finished (offscreen), in-process; excludes present, compositor and display"
}
```

Throughput corpus: fixed 64 MiB generated deterministically in memory by `term-bench`
(`bench/src/corpus.rs`), mixing ASCII, SGR (Select Graphic Rendition) color runs, Unicode
and wide characters; its FNV-1a checksum is committed in the source and checked before every
full run (amended in T7: a committed checksum pins the bytes without storing a 64 MiB file).
Latency: 1000 synthetic key events, echoed by a minimal child process, each timed until
the frame showing the echo has finished on the GPU, rendered offscreen. The app's own wake-up
and surface present are not in it (amended after the cycle 001 review). Idle: the pipeline
(emulator, renderer, pseudoterminal with an idle child) without a window, measured before
the corpus is generated.
Every numeric key is required; a missing or non-numeric key fails the check.

**Diagnostic keys (added during T7, optional for the gate).** On Windows the first run showed
ConPTY dominating both headline numbers (about 16 ms of latency is conhost's own repaint
cadence). Three more keys separate this program's cost from the pseudoterminal's:
`vt_throughput_mbps` (the corpus fed straight into the emulator, frames at 60 Hz) and
`latency_pipeline_p50_ms` / `latency_pipeline_p99_ms` (echo bytes read → GPU frame
finished). `check-bench.sh` validates them when present and does not require them, so the
five required keys above stay the contract the gate enforces.
