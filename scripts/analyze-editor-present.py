#!/usr/bin/env python3
"""Measure Rune native replay dispatch to the first unambiguously subsequent Metal presentation."""
import argparse
import csv
import json
import math
import re
import statistics
from pathlib import Path

MARK = re.compile(r"^rune-mark edit(\d+) \S+ (\d+(?:\.\d+)?)$", re.M)


def readings(label, directory):
    log = (directory / "window.log").read_text()
    if "rune-script-done" not in log or "rune-script-error" in log:
        raise ValueError(f"Incomplete replay in {directory}")
    lines = (directory / "trace.jsonl").read_text().splitlines()
    # Terminating a window after its save can leave only the trailing JSONL line unfinished.
    records = [json.loads(line) for line in lines if line.endswith("}")]
    header = records[0]
    if header.get("clock") != "wall" or header.get("timestamp") != "cpu-submit":
        raise ValueError(f"A native wall-clock trace is required in {directory}")
    frames = [r for r in records if "t" in r]
    marks = [(int(i), float(seconds) * 1000) for i, seconds in MARK.findall(log)]
    if not marks:
        raise ValueError(f"No edit marks in {directory}")
    for n, (index, mark) in enumerate(marks):
        row = dict(run=label, edit=index, dispatch_ms=round(mark, 3), submitted_ms="",
                   metal_presented_ms="", frame_cpu_ms="", latency_ms="", status="ambiguous")
        # Replay prints dispatch to 1 ms. An adjacent submission could have preceded the key.
        if any(abs(f["t"] - mark) <= 0.5001 for f in frames):
            yield row
            continue
        frame = next((f for f in frames if f["t"] > mark and isinstance(f.get("present_ms"), (int, float))), None)
        if frame is None or (n + 1 < len(marks) and frame["t"] >= marks[n + 1][1]):
            raise ValueError(f"No displayed frame before the next edit in {label}, edit {index}")
        row.update(submitted_ms=frame["t"], metal_presented_ms=frame["present_ms"],
                   frame_cpu_ms=round(frame["quality"]["cpu_ms"], 3),
                   latency_ms=round(frame["present_ms"] - mark, 3), status="measured")
        yield row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+", metavar="LABEL=DIRECTORY")
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    rows = []
    for run in args.runs:
        label, directory = run.split("=", 1)
        sample = list(readings(label, Path(directory)))
        rows.extend(sample)
        values = sorted(r["latency_ms"] for r in sample if r["status"] == "measured")
        if not values:
            raise ValueError(f"No unambiguous samples in {label}")
        p95 = values[math.ceil(len(values) * 0.95) - 1]
        print(f"{label}: {len(values)}/{len(sample)} measured, median {statistics.median(values):.2f} ms, p95 {p95:.2f} ms")
    if args.csv:
        with args.csv.open("w", newline="") as output:
            writer = csv.DictWriter(output, fieldnames=list(rows[0]), lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)


if __name__ == "__main__":
    main()
