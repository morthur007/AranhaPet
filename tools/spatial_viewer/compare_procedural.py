#!/usr/bin/env python3
"""Generate a synchronized, body-relative comparison of two ground motor runs."""
import argparse
import json
import math
from pathlib import Path

from build import read_frames
from procedural_sheet import SPECIES

# Use the settled portion of each maneuver in the existing automatic route.
WINDOWS = {
    "sprint": (slice(155, 241), "Corrida reta"),
    "diagonal": (slice(635, 721), "Deslocamento diagonal"),
    "ccw": (slice(755, 841), "Giro anti-horário"),
    "cw": (slice(875, 961), "Giro horário"),
}


def comparison_poses(frames, window):
    selected = frames[window]
    if len(selected) != window.stop - window.start:
        raise ValueError("incomplete maneuver")
    poses = []
    for frame in selected:
        ox, oy, oz = frame["body"]
        yaw = frame["angles"][0]
        cosine, sine = math.cos(yaw), math.sin(yaw)

        def body_point(point):
            x, y, z = point[0] - ox, point[1] - oy, point[2] - oz
            return [round(x * cosine + y * sine, 2), round(-x * sine + y * cosine, 2), round(z, 2)]

        if any(leg["joints"] is None for leg in frame["legs"]):
            raise ValueError(f"comparison requires valid IK at tick {frame['tick']}")
        legs = [[leg["stance"], [body_point(joint) for joint in leg["joints"]]]
                for leg in frame["legs"]]
        poses.append({"legs": legs, "speed": round(frame["speed"], 1),
                      "yawRate": round(frame["yawRate"], 3)})
    return {"rig": selected[0]["rig"], "poses": poses}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("current", type=Path)
    parser.add_argument("output", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--diagonal", action="store_true", help="compare diagonal translation")
    mode.add_argument("--pivot", action="store_true", help="compare both stationary turn directions")
    args = parser.parse_args()
    frames = {species: [read_frames(directory / f"{species}.jsonl")
                         for directory in (args.previous, args.current)] for species in SPECIES}
    if args.pivot:
        modes, title = ("ccw", "cw"), "Passada no giro parado"
    elif args.diagonal:
        modes, title = ("diagonal",), "Passada em diagonal"
    else:
        modes, title = ("sprint",), "Passada em corrida reta"
    data = {mode: {species: [comparison_poses(trace, WINDOWS[mode][0]) for trace in pair]
                   for species, pair in frames.items()} for mode in modes}
    template = Path(__file__).with_name("compare_procedural.html").read_text(encoding="utf-8")
    options = "".join(f'<option value="{species}">{label}</option>' for species, label in SPECIES.items())
    maneuvers = "".join(f'<option value="{mode}">{WINDOWS[mode][1]}</option>' for mode in modes)
    page = (template.replace("__SPECIES__", options, 1)
            .replace("__MANEUVERS__", maneuvers, 1)
            .replace("__TITLE__", title, 1)
            .replace("__COMPARISON__", json.dumps(data, separators=(",", ":"), allow_nan=False), 1))
    args.output.write_text(page, encoding="utf-8")


if __name__ == "__main__":
    main()
