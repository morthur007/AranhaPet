#!/usr/bin/env python3
"""Report distance-phase coverage and check the frozen H4 A4 cases."""

import argparse
import math

from pathlib import Path

from h4_a4_baseline import measure_run, read_tsv, write_tsv

SPECIES = ("phidippus_regius", "trochosa_ruricola", "latrodectus_occidentalis")
PHASE_BINS = 12


def benchmark(root):
    before = root / "reference"
    after = root / "transitions"
    if not (before / "a02-throughput.tsv").is_file():
        return False
    controls = {row["component"]: row for row in read_tsv(before / "a02-throughput.tsv")}
    rows = []
    for row in read_tsv(after / "a02-throughput.tsv"):
        old = controls[row["component"]]
        rows.append((row["component"], old["calls"], row["calls"], old["calls_per_s"], row["calls_per_s"]))

    def accepted_ticks(directory):
        return sum(
            len(read_tsv(directory / species / "stride-calibration" / "a3b-transitions" / "governor.tsv"))
            for species in SPECIES
        )

    before_ticks, after_ticks = map(accepted_ticks, (before, after))
    before_rate = before_ticks / float((root / "reference.seconds").read_text())
    after_rate = after_ticks / float((root / "transitions.seconds").read_text())
    rows.append(("experiment_tick", before_ticks, after_ticks, before_rate, after_rate))
    write_tsv(root / "a4-benchmark.tsv", (
        "component", "reference_calls", "a4_calls", "reference_calls_per_s", "a4_calls_per_s",
    ), rows)
    # Single-host paired end-to-end comparison; component timing is diagnostic.
    return after_rate >= 0.90 * before_rate


def report(root, matrix_baseline):
    transitions = root / "transitions"
    regressions = []
    for case in read_tsv(matrix_baseline):
        name, label = case["species"], case["case"]
        table = root / "matrix" / name / "stride-calibration" / "summary.tsv"
        rows = [row for row in read_tsv(table) if row["case"] == label] if table.is_file() else []
        status = "MISSING"
        if len(rows) == 1:
            row = rows[0]
            try:
                same_parameters = (
                    abs(float(row["speed_bl_s"]) - float(case["speed_bl_s"])) <= 1e-6
                    and abs(float(row["planned_stroke_u"]) - float(case["planned_stroke_u"])) <= 1e-6
                )
            except ValueError:
                same_parameters = False
            status = row["status"] if same_parameters else "PARAMETERS_CHANGED"
        regressions.append((name, label, status))
    write_tsv(root / "a4-regressions.tsv", ("species", "case", "status"), regressions)

    scorecard = []
    passing = []
    for species in SPECIES:
        case = transitions / species
        summary = dict(
            line.split("=", 1)
            for line in (case / "a3b-governor.txt").read_text().splitlines()
            if "=" in line
        )
        replay = case / "stride-calibration" / "a3b-transitions"
        phases = read_tsv(replay / "distance-phase.tsv")
        speed = {row["tick"]: float(row["actual_u_s"]) for row in read_tsv(replay / "governor.tsv")}
        moving = [row for row in phases if speed[row["tick"]] > 1e-8]
        certified = [row for row in moving if int(row["stop_preview_ticks"]) > 0]
        bins = {
            math.floor((float(row["cycle_phase"]) % 1.0) * PHASE_BINS)
            for row in certified
        }
        launches = []
        previous = "-"
        for row in moving:
            group = row["active_group"]
            if group != "-" and group != previous:
                launches.append(group)
            previous = group
        repeats = sum(a == b for a, b in zip(launches, launches[1:]))
        valid_phase = len(bins) == PHASE_BINS and len(moving) == len(certified)
        if summary["status"] == "PASS":
            passing.append(species)
        scorecard.append((
            species, summary["status"], len(moving), len(certified), len(bins),
            len(launches), repeats, "PASS" if valid_phase else "FAIL",
            summary.get("tracking_distance_ratio", ""), summary.get("min_reach_u", ""),
        ))

    write_tsv(root / "a4-scorecard.tsv", (
        "species", "transitions", "moving_ticks", "stop_preview_ticks_certified",
        "phase_bins_covered", "swing_entries", "repeated_group_entries",
        "phase_coverage", "distance_tracking", "min_reach_u",
    ), scorecard)
    measure_run(transitions, passing)
    throughput_ok = benchmark(root)
    matrix_ok = (
        len(set((name, label) for name, label, _ in regressions)) == len(regressions) == 12
        and all(row[-1] == "PASS" for row in regressions)
    )
    transition_ok = len(passing) == len(SPECIES) and all(row[7] == "PASS" for row in scorecard)
    for label, passed in (
        ("frozen_matrix", matrix_ok), ("async_stop_and_transitions", transition_ok),
        ("paired_throughput", throughput_ok),
    ):
        print(f"{label}={'PASS' if passed else 'FAIL'}")
    for name, label, status in regressions:
        if status != "PASS":
            print(f"{name}/{label}: {status}")
    return matrix_ok and transition_ok and throughput_ok


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--matrix-baseline", type=Path, default=Path("docs/h4-a2b-a02-baseline.tsv"))
    args = parser.parse_args()
    raise SystemExit(0 if report(args.root, args.matrix_baseline) else 1)
