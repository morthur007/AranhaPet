#!/usr/bin/env python3
"""Measure endpoint closure up to XY translation on certified A4 replays."""

import argparse
import csv
import math
import sys
from itertools import pairwise
from pathlib import Path

from h24_replay import read_trace
from h4_a4_baseline import read_tsv

STEP_HZ = 60.0


def geometry(frame):
    legs = sorted(frame["legs"], key=lambda leg: leg["name"])
    if len(legs) != 8 or any(not leg["valid"] or len(leg["joints"]) != 8 for leg in legs):
        raise ValueError(f"invalid geometry at tick {frame['tick']}")
    return legs


def velocity(before, at):
    return tuple((now - old) * STEP_HZ for old, now in zip(before, at, strict=True))


def compare(a, b, prev_a, prev_b):
    dx, dy = (end - start for start, end in zip(a["body"][:2], b["body"][:2], strict=True))
    joints = []
    joint_speeds = []
    feet = []
    contacts = True
    for x, y, px, py in zip(*(geometry(f) for f in (a, b, prev_a, prev_b)), strict=True):
        if len({leg["name"] for leg in (x, y, px, py)}) != 1:
            raise ValueError("inconsistent leg identity")
        contacts &= x["stance"] == y["stance"]
        foot = y["target"]
        feet.append(math.dist(x["target"], (foot[0] - dx, foot[1] - dy, foot[2])))
        for p, q, pp, pq in zip(x["joints"], y["joints"], px["joints"], py["joints"], strict=True):
            joints.append(math.dist(p, (q[0] - dx, q[1] - dy, q[2])))
            joint_speeds.append(math.dist(velocity(pp, p), velocity(pq, q)))
    yaw_delta = a["body"][2] - b["body"][2]
    return (
        math.hypot(dx, dy), int(contacts), max(feet), max(joints), max(joint_speeds),
        abs(a["pose"][0] - b["pose"][0]),
        max(abs(x - y) for x, y in zip(a["pose"][1:], b["pose"][1:], strict=True)),
        abs(math.atan2(math.sin(yaw_delta), math.cos(yaw_delta))),
        abs(a["body"][3] - b["body"][3]),
        abs(a["body"][4] - b["body"][4]),
    )


def rows(root):
    for species in sorted(root.iterdir()):
        case = species / "stride-calibration" / "a3b-transitions"
        if not (case / "walk.tsv").is_file():
            continue
        trace = read_trace(case / "walk.tsv")
        if trace["status"] != "PASS":
            raise ValueError(f"{species.name}: expected a passing transition trace")
        frames = {frame["tick"]: frame for frame in trace["frames"]}
        if len(frames) != len(trace["frames"]):
            raise ValueError(f"{species.name}: duplicate trace ticks")
        reference = geometry(frames[min(frames)])[0]["name"]
        phase = {
            int(row["tick"]): float(row["cycle_phase"])
            for row in read_tsv(case / "distance-phase.tsv")
        }
        for segment in read_tsv(case / "governor-segments.tsv"):
            count = int(segment["steady_ticks"])
            if count < 2:
                continue
            end = int(segment["end_tick"])
            samples = [frames[tick] for tick in range(end - count + 1, end + 1)]
            touchdowns = [
                b for a, b in pairwise(samples)
                if not geometry(a)[0]["stance"] and geometry(b)[0]["stance"]
            ]
            for a, b in pairwise(touchdowns):
                yield (
                    species.name, segment["segment"], reference, a["tick"], b["tick"],
                    phase[b["tick"]] - phase[a["tick"]],
                    *compare(a, b, frames[a["tick"] - 1], frames[b["tick"] - 1]),
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("transitions", type=Path)
    args = parser.parse_args()
    result = list(rows(args.transitions))
    if not result:
        raise SystemExit("no complete touchdown cycles in steady windows")
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow((
        "species", "segment", "reference_leg", "start_tick", "end_tick", "phase_travel_cycles",
        "travel_u",
        "contact_match", "max_foot_error_u", "max_joint_error_u", "max_joint_velocity_error_u_s",
        "pose_height_error_u", "body_tilt_error_rad", "heading_error_rad", "body_speed_error_u_s",
        "yaw_rate_error_rad_s",
    ))
    writer.writerows(result)
