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


HUNT_PHASES = {"Explore", "Drink", "Observe", "Rest", "Orient", "Approach", "Pursue", "Intercept", "Search", "Stalk", "Prepare",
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


WEB_PHASES = {"Drink", "Survey", "Rest", "Weave", "Watch", "Respond", "Wrap", "Feed", "Repair", "Done"}
WEB_EVENTS = {"Laid", "Crossed", "Bypassed", "Snared", "Escaped", "Broken",
              "Vibration", "Repaired", "Immobilized", "Fed"}
VISITOR_STATES = {"Crossing", "Bypassed", "Escaped", "Retained", "Immobilized", "Consumed"}


def points(value, dimension):
    return isinstance(value, list) and len(value) == 2 and all(finite_vector(p, dimension) for p in value)


def read_web(web):
    if (not isinstance(web, dict) or web.get("phase") not in WEB_PHASES
            or not finite_vector([web.get("silk")], 1) or web["silk"] < 0
            or not isinstance(web.get("events"), list)
            or any(not isinstance(event, str) or event not in WEB_EVENTS for event in web["events"])
            or not isinstance(web.get("strands"), list) or not isinstance(web.get("visitors"), list)):
        raise ValueError("invalid web frame")

    def strand(item):
        if (not isinstance(item, dict) or item.get("material") not in {"support", "capture"}
                or not points(item.get("points"), 2)):
            raise ValueError("invalid planar strand")
        return {key: item[key] for key in ("points", "material")}

    strands = []
    for item in web["strands"]:
        row = strand(item)
        if (not finite_vector([item.get("condition"), item.get("load")], 2)
                or not 0 <= item["condition"] <= 1 or item["load"] < 0):
            raise ValueError("invalid strand load")
        strands.append({**row, "condition": item["condition"], "load": item["load"]})
    visitors = []
    for item in web["visitors"]:
        if (not isinstance(item, dict) or item.get("kind") not in {"ant", "fly", "cricket", "caterpillar"}
                or item.get("state") not in VISITOR_STATES or not finite_vector(item.get("position"), 3)
                or not points(item.get("lane"), 3) or type(item.get("visible")) is not bool
                or not finite_vector([item.get("radius"), item.get("nutrition")], 2)
                or item["radius"] <= 0 or not 0 <= item["nutrition"] <= 1):
            raise ValueError("invalid visitor")
        row = {key: item[key] for key in ("kind", "state", "position", "radius",
                                                    "nutrition", "lane", "visible")}
        if "heading" in item:
            if not finite_vector([item["heading"]], 1):
                raise ValueError("invalid prey heading")
            row["heading"] = item["heading"]
        if "wrapping" in item:
            if not finite_vector([item["wrapping"]], 1) or item["wrapping"] < 0:
                raise ValueError("invalid wrapping length")
            row["wrapping"] = item["wrapping"]
        visitors.append(row)
    drawing = web.get("drawing")
    planar = web.get("planar", False)
    anchors = web.get("anchors", [])
    if type(planar) is not bool or not isinstance(anchors, list):
        raise ValueError("invalid planar web topology")
    for node in anchors:
        if (not isinstance(node, dict) or not finite_vector(node.get("position"), 2)
                or node.get("role") not in {"Fixed", "Mobile", "Sacrificial", "Released"}):
            raise ValueError("invalid silk node")
    return {"phase": web["phase"], "silk": web["silk"], "events": web["events"], "strands": strands,
            "visitors": visitors, "drawing": None if drawing is None else strand(drawing),
            "planar": planar, "anchors": anchors}


def read_senses(senses):
    if not isinstance(senses, dict) or not isinstance(senses.get("places"), list):
        raise ValueError("invalid perception frame")
    focus = senses.get("focus")
    if focus is not None:
        if (not isinstance(focus, dict) or focus.get("channel") not in (
                    "peripheral", "inspection", "ground", "silk")
                or not finite_vector(focus.get("position"), 2)
                or not finite_vector([focus.get("uncertainty"), focus.get("confidence")], 2)
                or focus["uncertainty"] < 0 or not 0 <= focus["confidence"] <= 1
                or type(focus.get("current")) is not bool):
            raise ValueError("invalid prey estimate")
        focus = {key: focus[key] for key in ("position", "uncertainty", "channel", "current", "confidence")}
    places = []
    for place in senses["places"]:
        if (not isinstance(place, dict) or place.get("kind") not in ("anchor", "interest")
                or not finite_vector(place.get("position"), 2)):
            raise ValueError("invalid remembered landmark")
        places.append({"kind": place["kind"], "position": place["position"]})
    return {"focus": focus, "places": places}


def read_needs(needs):
    fields = ("hunger", "energy", "fatigue", "hydration", "curiosity", "fear")
    if not isinstance(needs, dict):
        raise ValueError("invalid needs")
    values = [needs.get(field) for field in fields]
    silk = needs.get("silk")
    if (not finite_vector(values, len(fields)) or any(not 0 <= value <= 1 for value in values)
            or silk is not None and (not finite_vector([silk], 1) or not 0 <= silk <= 1)):
        raise ValueError("invalid normalized need")
    return {**dict(zip(fields, values)), "silk": silk}


STRATEGIES = ("leap", "close_leap", "predictive_lunge", "close_lunge", "swift_wrap", "deliberate_wrap",
              "sweep_last_sighting", "check_landmark", "wide_web", "focused_web")


def read_experience(experience):
    if not isinstance(experience, dict):
        raise ValueError("invalid experience frame")
    decision = experience.get("decision")
    if decision is not None:
        if (not isinstance(decision, dict) or decision.get("strategy") not in STRATEGIES
                or not isinstance(decision.get("candidates"), list) or len(decision["candidates"]) != 2):
            raise ValueError("invalid strategy decision")
        candidates = []
        for row in decision["candidates"]:
            if (not isinstance(row, dict) or row.get("strategy") not in STRATEGIES
                    or not finite_vector([row.get("probability"), row.get("utility")], 2)
                    or not 0 <= row["probability"] <= 1
                    or type(row.get("attempts")) is not int or row["attempts"] < 0):
                raise ValueError("invalid strategy candidate")
            candidates.append({key: row[key] for key in ("strategy", "probability", "utility", "attempts")})
        if decision["strategy"] not in [candidate["strategy"] for candidate in candidates]:
            raise ValueError("strategy missing from candidates")
        decision = {"strategy": decision["strategy"], "candidates": candidates}
    outcome = experience.get("outcome")
    if outcome is not None:
        if (not isinstance(outcome, dict) or outcome.get("strategy") not in STRATEGIES
                or type(outcome.get("success")) is not bool
                or not finite_vector([outcome.get("benefit"), outcome.get("cost")], 2)
                or not all(0 <= outcome[key] <= 1 for key in ("benefit", "cost"))):
            raise ValueError("invalid strategy outcome")
        outcome = {key: outcome[key] for key in ("strategy", "success", "benefit", "cost")}
    return {"decision": decision, "outcome": outcome}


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
            if "web" in f:
                frame["web"] = read_web(f["web"])
            if "senses" in f:
                frame["senses"] = read_senses(f["senses"])
            if "needs" in f:
                frame["needs"] = read_needs(f["needs"])
            if "experience" in f:
                frame["experience"] = read_experience(f["experience"])
            if "life" in f:
                life = f["life"]
                if (not isinstance(life, dict)
                        or not finite_vector([life.get("seconds"), life.get("rate"), life.get("health")], 3)
                        or life["seconds"] < 0 or not 1 <= life["rate"] <= 60
                        or not 0 <= life["health"] <= 1
                        or type(life.get("meals")) is not int or life["meals"] < 0
                        or life.get("death") not in (None, "Starvation", "Dehydration", "Exhaustion")):
                    raise ValueError("invalid vital state")
                frame["life"] = {key: life[key] for key in ("seconds", "health", "meals", "death")}
                frame["tickRate"] = life["rate"]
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
