#!/usr/bin/env python3
"""Package actual Rust JSONL poses into an offline WebGL replay."""
import argparse
import json
import math
from pathlib import Path


def finite_vector(value, n):
    return isinstance(value, list) and len(value) == n and all(
        type(x) in (float, int) and math.isfinite(x) for x in value
    )


RIG_IDS = {"phidippus_regius", "trochosa_ruricola", "latrodectus_occidentalis"}


def read_rig(frame):
    rig = frame["rig"]
    if (not isinstance(rig, dict) or rig.get("id") not in RIG_IDS
            or not finite_vector([rig.get("extent"), frame.get("speed"), frame.get("yawRate")], 3)
            or rig["extent"] <= 0 or frame["speed"] < 0 or type(frame.get("limited")) is not bool):
        raise ValueError("invalid rig or ground telemetry")
    for key in ("prosoma", "abdomen"):
        ellipsoid = rig.get(key)
        if (not isinstance(ellipsoid, list) or len(ellipsoid) != 2
                or not all(finite_vector(v, 3) for v in ellipsoid)
                or any(r <= 0 for r in ellipsoid[1])):
            raise ValueError(f"invalid body ellipsoid {key}")
    tick_rate = frame.get("tickRate", 60)
    if not finite_vector([tick_rate], 1) or tick_rate <= 0:
        raise ValueError("invalid laboratory tick rate")
    return {
        "tickRate": tick_rate,
        "rig": {key: rig[key] for key in ("id", "extent", "prosoma", "abdomen")},
        **{key: frame[key] for key in ("speed", "yawRate", "limited")},
    }


HUNT_PHASES = {"Observe", "Orient", "Approach", "Pursue", "Intercept", "Stalk", "Prepare",
               "Impulse", "Flight", "Lunge", "Land", "Recover", "Feed", "Done"}
PREY_STATES = {"Free", "Detected", "Attacked", "Held", "Immobilized", "Escaped", "Consumed"}
ECO_EVENTS = {"Landed", "TookOff", "Vibration", "Detected", "Attacked",
              "Held", "Escaped", "Immobilized", "Consumed"}


def read_hunt(hunt):
    if (not isinstance(hunt, dict) or hunt.get("phase") not in HUNT_PHASES
            or not isinstance(hunt.get("events"), list)
            or any(event not in ECO_EVENTS for event in hunt["events"])
            or not isinstance(hunt.get("prey"), list)
            or not isinstance(hunt.get("obstacles"), list)):
        raise ValueError("invalid hunt frame")
    speed = {}
    if "speedBL" in hunt:
        value = hunt["speedBL"]
        if not finite_vector([value], 1) or value < 0:
            raise ValueError("invalid hunt speed")
        speed["speedBL"] = value
    prey = []
    for item in hunt["prey"]:
        if (not isinstance(item, dict) or item.get("kind") not in {"ant", "fly", "cricket", "caterpillar"}
                or item.get("state") not in PREY_STATES or not finite_vector(item.get("position"), 3)
                or not finite_vector([item.get("radius"), item.get("nutrition"), item.get("heading", 0)], 3)
                or item["radius"] <= 0 or not 0 <= item["nutrition"] <= 1):
            raise ValueError("invalid prey state")
        prey.append({**{key: item[key] for key in ("kind", "state", "position", "radius", "nutrition")},
                     "heading": item.get("heading", 0)})
    obstacles = hunt["obstacles"]
    if any(not isinstance(rect, list) or len(rect) != 2
           or not all(finite_vector(point, 2) for point in rect)
           or any(a >= b for a, b in zip(*rect)) for rect in obstacles):
        raise ValueError("invalid hunt obstacle")
    return {"phase": hunt["phase"], **speed, "events": hunt["events"],
            "prey": prey, "obstacles": obstacles}


def read_frames(path):
    frames = []
    with path.open(encoding="utf-8") as stream:
        for line_no, line in enumerate(stream, 1):
            f = json.loads(line)
            if (type(f.get("tick")) is not int or f["tick"] < 0
                    or (frames and f["tick"] != frames[-1]["tick"] + 1)
                    or not finite_vector(f.get("body"), 3)
                    or not finite_vector(f.get("angles"), 5)
                    or type(f.get("issues")) is not int or f["issues"] < 0
                    or not isinstance(f.get("legs"), list) or len(f["legs"]) != 8):
                raise ValueError(f"invalid frame at line {line_no}")
            legs = []
            for leg in f["legs"]:
                joints = leg.get("joints")
                if (type(leg.get("stance")) is not bool
                        or not finite_vector(leg.get("target"), 3)
                        or not finite_vector(leg.get("radii"), 7)
                        or any(r <= 0 for r in leg["radii"])
                        or (joints is not None and (not isinstance(joints, list)
                            or len(joints) != 8 or not all(finite_vector(p, 3) for p in joints)))):
                    raise ValueError(f"invalid leg at line {line_no}")
                # Whitelist numeric fields; never inject input strings into HTML.
                legs.append({key: leg[key] for key in ("stance", "target", "radii", "joints")})
            frame = {**{key: f[key] for key in ("tick", "body", "angles", "issues")}, "legs": legs}
            if "rig" in f:
                frame.update(read_rig(f))
            if "hunt" in f:
                frame["hunt"] = read_hunt(f["hunt"])
            frames.append(frame)
    if not frames:
        raise ValueError("empty pose trace")
    return frames


def render_viewer(frames):
    template = Path(__file__).with_name("viewer.html").read_text(encoding="utf-8")
    payload = json.dumps(frames, separators=(",", ":"), allow_nan=False)
    return template.replace("__POSE_DATA__", payload, 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    frames = read_frames(args.trace)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(render_viewer(frames), encoding="utf-8")
    print(f"{args.output}: {len(frames)} frames, {args.output.stat().st_size} bytes")


if __name__ == "__main__":
    main()
