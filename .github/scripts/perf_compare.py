#!/usr/bin/env python3
# Copyright (c) Vitaly Golik (mjojo)
"""Compare two criterion baselines and apply the performance budget.

Usage: perf_compare.py <criterion-dir> <base-baseline> <new-baseline> [--warn 10] [--fail 25]

A benchmark that is slower than the base by more than --warn percent is reported as a GitHub warning; by
more than --fail percent the script exits with status 1. A markdown table goes to $GITHUB_STEP_SUMMARY.
"""
import argparse
import json
import os
import sys
from pathlib import Path


def mean_ns(path: Path) -> float:
    with path.open(encoding="utf-8") as f:
        return json.load(f)["mean"]["point_estimate"]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("criterion_dir", type=Path)
    ap.add_argument("base")
    ap.add_argument("new")
    ap.add_argument("--warn", type=float, default=10.0)
    ap.add_argument("--fail", type=float, default=25.0)
    args = ap.parse_args()

    rows = []
    # target/criterion/<group>/<bench>/<baseline>/estimates.json (a group directory may nest benchmarks).
    for new in sorted(args.criterion_dir.glob(f"**/{args.new}/estimates.json")):
        bench_dir = new.parent.parent
        base = bench_dir / args.base / "estimates.json"
        name = bench_dir.relative_to(args.criterion_dir).as_posix()
        if not base.exists():
            rows.append((name, None, mean_ns(new), None))
            continue
        b, n = mean_ns(base), mean_ns(new)
        rows.append((name, b, n, (n - b) / b * 100.0 if b > 0 else 0.0))

    if not rows:
        print(f"no benchmarks found for baseline '{args.new}' in {args.criterion_dir}", file=sys.stderr)
        return 1

    def fmt(ns):
        if ns is None:
            return "-"
        for unit, div in (("s", 1e9), ("ms", 1e6), ("us", 1e3)):
            if ns >= div:
                return f"{ns / div:.2f} {unit}"
        return f"{ns:.0f} ns"

    failed = False
    lines = ["| Benchmark | Base | PR | Change |", "|---|---|---|---|"]
    for name, b, n, delta in rows:
        if delta is None:
            mark = "new"
        else:
            mark = f"{delta:+.1f}%"
            if delta > args.fail:
                mark += " FAIL"
                failed = True
                print(f"::error::{name} is {delta:.1f}% slower than the base (limit {args.fail:.0f}%)")
            elif delta > args.warn:
                mark += " warn"
                print(f"::warning::{name} is {delta:.1f}% slower than the base (warning at {args.warn:.0f}%)")
        lines.append(f"| `{name}` | {fmt(b)} | {fmt(n)} | {mark} |")

    table = "\n".join(lines)
    print(table)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as f:
            f.write(f"### Performance budget (warn +{args.warn:.0f}%, fail +{args.fail:.0f}%)\n\n{table}\n\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
