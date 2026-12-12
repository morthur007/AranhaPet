#!/usr/bin/env python3
"""Measure the H4 A4 phase baseline from an approved A3b replay."""

import csv
import math
import sys
from dataclasses import dataclass, field
from itertools import pairwise
from pathlib import Path
from statistics import mean, pstdev


@dataclass
class Frame:
    tick: int
    position: tuple[float, float]
    contacts: dict[str, bool] = field(default_factory=dict)


def read_frames(path):
    frames = {}
    frame = None
    for line in path.read_text().splitlines():
        fields = line.split("\t")
        if fields[0] == "F":
            tick = int(fields[1])
            if fields[2] != "ok" or tick in frames:
                raise ValueError(f"{path}: invalid frame at tick {tick}")
            frame = Frame(tick, (float(fields[4]), float(fields[5])))
            frames[tick] = frame
        elif fields[0] == "L" and frame is not None:
            leg = fields[1]
            if fields[3] != "1" or fields[2] not in ("0", "1") or leg in frame.contacts:
                raise ValueError(f"{path}: invalid contact at tick {frame.tick}")
            frame.contacts[leg] = fields[2] == "1"
    return frames


def measure_segment(frames, length, step_hz=60.0):
    legs = sorted(frames[0].contacts)
    if len(legs) != 8 or any(sorted(frame.contacts) != legs for frame in frames):
        raise ValueError("expected the same eight legs in every frame")
    distance = [0.0]
    for previous, current in pairwise(frames):
        if current.tick != previous.tick + 1:
            raise ValueError("nonconsecutive frame ticks")
        distance.append(distance[-1] + math.dist(previous.position, current.position))
    if not math.isfinite(distance[-1]):
        raise ValueError("nonfinite body travel")

    touchdowns = {leg: [] for leg in legs}
    liftoffs = {leg: [] for leg in legs}
    for i, (previous, current) in enumerate(pairwise(frames), 1):
        for leg in legs:
            if previous.contacts[leg] != current.contacts[leg]:
                events = touchdowns if current.contacts[leg] else liftoffs
                events[leg].append(i)

    # The first leg in the trace's sorted names is the phase origin only.
    # Signed offsets wrap to [-0.5, 0.5), so two groups near ±0.5 agree.
    reference = legs[0]
    cycles = []
    for start, end in pairwise(touchdowns[reference]):
        travel = distance[end] - distance[start]
        if travel <= 0.0:
            continue
        for leg in legs:
            for touchdown in touchdowns[leg]:
                if start <= touchdown < end:
                    phase = (distance[touchdown] - distance[start]) / travel
                    cycles.append((frames[touchdown].tick, reference, leg, (phase + 0.5) % 1.0 - 0.5))

    all_stance = mean(all(frame.contacts.values()) for frame in frames)
    summary = []
    for leg in legs:
        complete = []
        for start, end in pairwise(touchdowns[leg]):
            lift, = (i for i in liftoffs[leg] if start < i < end)
            complete.append((
                (distance[end] - distance[start]) / length,
                (distance[lift] - distance[start]) / length,
                (lift - start) / (end - start),
                (end - lift) / step_hz,
                (end - start) / step_hz,
            ))
        if complete:
            cycle, excursion, duty, swing, period = map(mean, zip(*complete))
            cadence = 1.0 / period
            jitter = pstdev(item[4] for item in complete) if len(complete) > 1 else None
        else:
            cycle = excursion = duty = swing = cadence = jitter = None
        summary.append((leg, len(complete), cycle, excursion, duty, all_stance, swing, cadence, jitter))
    return summary, cycles


def read_tsv(path):
    with path.open(newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def write_tsv(path, header, rows):
    with path.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(header)
        writer.writerows(rows)


def measure_run(root, species_names):
    summary, phases = [], []
    for name in species_names:
        case = root / name / "stride-calibration" / "a3b-transitions"
        with (case / "rig.tsv").open() as stream:
            metadata = next(csv.reader(stream, delimiter="\t"))
        length = float(metadata[2])
        if metadata[0] != "M" or not math.isfinite(length) or length <= 0:
            raise ValueError(f"{name}: invalid body length")
        frames = read_frames(case / "walk.tsv")
        for segment in read_tsv(case / "governor-segments.tsv"):
            steady = int(segment["steady_ticks"])
            if steady == 0:
                continue
            end = int(segment["end_tick"])
            # Use the same steady observation window as the A3b tracking gate.
            window = [frames[tick] for tick in range(end - steady + 1, end + 1)]
            metrics, offsets = measure_segment(window, length)
            summary.extend((name, segment["segment"], *row) for row in metrics)
            phases.extend((name, segment["segment"], *row) for row in offsets)
    write_tsv(root / "a4-baseline.tsv", (
        "species", "segment", "leg", "cycles", "cycle_bl", "stance_travel_bl",
        "duty_factor", "all_stance_fraction", "mean_swing_s", "cadence_hz", "cycle_jitter_s",
    ), summary)
    write_tsv(root / "a4-touchdown-phase.tsv", (
        "species", "segment", "tick", "reference_leg", "leg", "phase_offset_cycles",
    ), phases)



def run(root):
    gate = (root / "status.txt").read_text().splitlines()
    if "status=H4_A3B_REFERENCE_GOVERNOR_SAMPLED_PASS" not in gate:
        raise ValueError("A4 requires a passing A3b run")
    measure_run(root, [row["species"] for row in read_tsv(root / "a3b-summary.tsv")])


if __name__ == "__main__":
    run(Path(sys.argv[1]))
