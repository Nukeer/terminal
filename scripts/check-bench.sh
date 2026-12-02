#!/usr/bin/env bash
# check-bench.sh — validates bench/report.json against contracts/bench-report.md (ADR 0003/0004).
#
# Usage:
#   scripts/check-bench.sh [REPORT]                       # schema check only
#   scripts/check-bench.sh [REPORT] --against BASELINE    # schema + regression gate (> 10 %)
#
# What it measures: that every required metric exists and is numeric, and (with --against)
# that no metric regressed beyond the threshold. It does NOT judge whether the numbers are good.
set -euo pipefail

REPORT="${1:-bench/report.json}"
BASELINE=""
if [[ "${2:-}" == "--against" ]]; then BASELINE="${3:?--against needs a baseline path}"; fi
THRESHOLD="${BENCH_REGRESSION_PCT:-10}"

[[ -f "$REPORT" ]] || { echo "✗ $REPORT does not exist — run term-bench first." >&2; exit 1; }

# UTF-8 output regardless of the console code page (Windows defaults to cp1252).
PYTHONIOENCODING=utf-8 python3 - "$REPORT" "$BASELINE" "$THRESHOLD" <<'PY'
import json, math, sys

report_path, baseline_path, threshold = sys.argv[1], sys.argv[2], float(sys.argv[3])
# metric -> True when higher is better
METRICS = {
    "throughput_mbps": True,
    "latency_p50_ms": False,
    "latency_p99_ms": False,
    "idle_rss_mb": False,
    "idle_cpu_pct": False,
}
# Absolute changes too small to mean anything. Idle CPU is counted in scheduler ticks
# (15.6 ms on Windows = 0.31 % of a 5 s window): 0.00 / 0.31 / 0.93 % were three runs of the
# same build. A relative gate on such a value is noise, so it also needs to move > 1 point.
NOISE_FLOOR = {"idle_cpu_pct": 1.0}
# Diagnostic keys: validated when present, never required (contracts/bench-report.md).
OPTIONAL = ("vt_throughput_mbps", "latency_pipeline_p50_ms", "latency_pipeline_p99_ms")

def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        sys.exit(f"✗ {path}: unreadable or invalid JSON ({e})")

report = load(report_path)
bad = []
if report.get("schema") != 1:
    bad.append(f"schema must be 1, got {report.get('schema')!r}")
if report.get("os") not in ("windows", "linux", "macos"):
    bad.append(f"os must be windows|linux|macos, got {report.get('os')!r}")
def numeric(v):
    return not isinstance(v, bool) and isinstance(v, (int, float)) and math.isfinite(v) and v >= 0

for key in METRICS:
    v = report.get(key)
    if not numeric(v):
        bad.append(f"{key} missing or not a non-negative number (got {v!r})")
for key in OPTIONAL:
    if key in report and not numeric(report[key]):
        bad.append(f"{key} present but not a non-negative number (got {report[key]!r})")
if bad:
    for b in bad:
        print(f"✗ {b}")
    sys.exit(1)
print(f"✓ {report_path}: schema 1, all {len(METRICS)} metrics present and numeric ({report['os']})")

if baseline_path:
    base = load(baseline_path)
    if base.get("os") != report["os"]:
        sys.exit(f"✗ baseline is for {base.get('os')!r}, report is for {report['os']!r}")
    regressions = []
    for key, higher_better in METRICS.items():
        old, new = base.get(key), report[key]
        if not isinstance(old, (int, float)) or old == 0:
            continue
        change = (new - old) / old * 100
        worse = -change if higher_better else change
        # Below its noise floor a change is not a regression, whatever the percentage.
        within_noise = abs(new - old) <= NOISE_FLOOR.get(key, 0)
        failed = worse > threshold and not within_noise
        mark = "✗" if failed else "✓"
        note = " (within noise floor)" if worse > threshold and within_noise else ""
        print(f"  {mark} {key}: {old} -> {new} ({change:+.1f} %){note}")
        if failed:
            regressions.append(key)
    if regressions:
        sys.exit(f"✗ regression above {threshold:g} % in: {', '.join(regressions)}")
    print(f"✓ no metric regressed more than {threshold:g} %")
PY
