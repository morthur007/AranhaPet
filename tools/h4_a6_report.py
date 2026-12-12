#!/usr/bin/env python3
"""Independent A6 report: exact nine loaded points, 18 edges and 9 restarts."""
import argparse
import csv
import math
from pathlib import Path

PACES = ("creep", "walk", "run")
TARGETS = {
    "phidippus_regius": (0.09, 0.54, 2.4),
    "trochosa_ruricola": (0.09, 0.75, 3.0),
    "latrodectus_occidentalis": (0.06, 0.36, 1.5),
}


def rows(path):
    with path.open(newline="") as file:
        return list(csv.DictReader(file, delimiter="\t"))


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def close(actual, expected, tolerance=1e-6):
    return math.isfinite(actual) and abs(actual - expected) <= tolerance


def trace_gate(path):
    previous = -1
    status = None
    velocity = float("nan")
    with path.open() as file:
        for line in file:
            p = line.rstrip("\n").split("\t")
            if p[0] == "F":
                tick = int(p[1])
                require(tick == previous + 1 and p[2] == "ok", "invalid trace frame")
                previous = tick
                velocity = float(p[7])
                require(math.isfinite(velocity) and velocity >= -1e-8, "invalid body velocity")
            elif p[0] == "S":
                require(status is None, "duplicate final trace status")
                status = p[1]
    require(previous > 0 and status == "PASS" and close(velocity, 0.0), "trace did not finish in rest")


def check(root, name, speeds):
    species = root / name
    summary = dict(line.split("=", 1) for line in (species / "a6-summary.txt").read_text().splitlines() if "=" in line)
    require(summary.get("status") == "PASS", summary.get("reason", "dynamic failed"))
    library = rows(species / "a6-library.tsv")
    require(len(library) == 3, "missing/duplicate library entries")
    by_pace = {r["pace"]: r for r in library}
    require(set(by_pace) == set(PACES), "wrong library pace identities")
    decel = speeds[2] * 164.0 * 60.0 / 5.0
    for pace, speed in zip(PACES, speeds):
        r = by_pace[pace]
        require(r["status"] == "PASS" and close(float(r["speed_bl_s"]), speed), "library speed changed")
        require(close(float(r["decel_u_s2"]), decel), "braking changed")
    directory = species / "stride-calibration/a6-transitions"
    transitions = rows(directory / "a6-transitions.tsv")
    expected = {("TRANSITION", a, b) for a in PACES for b in PACES if a != b}
    expected |= {("STOP_RESTART", a, a) for a in PACES}
    expected.add(("FINAL_STOP", "creep", "stop"))
    keys = [(r["kind"], r["from"], r["to"]) for r in transitions]
    require(len(keys) == len(set(keys)) == len(expected) and set(keys) == expected, "missing/duplicate transition")
    for r in transitions:
        require(r["status"] == "PASS" and int(r["end_tick"]) > int(r["start_tick"]), "failed transition")
        target = 0.0 if r["to"] == "stop" else speeds[PACES.index(r["to"])] * 164.0
        require(close(float(r["target_u_s"]), target), "wrong transition target")
        require(close(float(r["end_speed_u_s"]), target, 0.05 * target + 1e-6), "derated endpoint")
        require(0 <= int(r["max_zero_gap"]) <= 3, "involuntary stall")
        if r["kind"] == "TRANSITION":
            require(int(r["accepted_blends"]) == 4 and int(r["attempts"]) >= 4, "incomplete interpolation")
        else:
            require(1 <= int(r["braking_ticks"]) <= 6, "slow braking")
    previous = 0
    with (directory / "governor.tsv").open(newline="") as file:
        for r in csv.DictReader(file, delimiter="\t"):
            tick = int(r["tick"])
            actual = float(r["actual_u_s"])
            require(tick == previous + 1 and math.isfinite(actual), "governor clock mismatch")
            if actual > 1e-8:
                require(int(r["stop_preview_ticks"]) > 0, "moving without Stop proof")
            previous = tick
    require(previous > 0, "missing governor observations")
    trace_gate(directory / "walk.tsv")
    return len(library), 6, 3


def main(root):
    results = []
    for name, speeds in TARGETS.items():
        try:
            points, transitions, restarts = check(root, name, speeds)
            results.append((name, "PASS", points, transitions, restarts, ""))
        except (OSError, ValueError, KeyError, IndexError) as exc:
            results.append((name, "FAIL", 0, 0, 0, str(exc)))
    with (root / "a6-scorecard.tsv").open("w", newline="") as file:
        writer = csv.writer(file, delimiter="\t", lineterminator="\n")
        writer.writerow(("species", "status", "points", "transitions", "restarts", "reason"))
        writer.writerows(results)
    for row in results:
        print("\t".join(map(str, row)))
    return all(r[1] == "PASS" for r in results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    raise SystemExit(0 if main(parser.parse_args().root) else 1)
