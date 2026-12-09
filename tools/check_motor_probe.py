"""Independent fail-closed gate for the actual motor probe and world suite."""
import argparse
import csv
import math
from pathlib import Path

RATES = (0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3)
ANGLES = (1., 15., 45., 90., 180., 360.)
WORLD_SCENARIOS = {"carried_then_occluded", "maximized_window", "occluded_span", "rail_corner_hard",
                   "rail_corner_hard_mirror", "rail_corner_smooth", "rail_corner_smooth_mirror",
                   "rail_loop_window", "rail_loop_window_mirror", "rail_straight", "rail_switch_T",
                   "screen_border_loop", "screen_border_loop_mirror", "switch_carried", "window_close",
                   "window_drag", "window_fast_move", "window_resize"}
# Independent hard checks for the previously failing routes and their mirrors.
# Other fixture-specific requirements are still enforced by the Rust suite.
TRANSLATION_REQUIRED = {"rail_corner_hard", "rail_corner_hard_mirror", "rail_corner_smooth",
                        "rail_corner_smooth_mirror", "rail_loop_window", "rail_loop_window_mirror",
                        "screen_border_loop", "screen_border_loop_mirror"}
GOAL_REQUIRED = {"rail_corner_hard", "rail_corner_hard_mirror", "rail_corner_smooth",
                 "rail_corner_smooth_mirror", "rail_straight", "rail_switch_T", "switch_carried"}


def expected_keys(stride):
    if not 0 < stride <= 120 or 120 % stride:
        raise ValueError("stride must divide 120")
    starts = {(0., 0), (45., 120)} | {(v, t) for v in (15., 25., 35., 45.) for t in range(60, 181, stride)}
    keys = {("dense", v, t, sign * w, 180., "constant")
            for v, t in starts for w in RATES for sign in (-1, 1)}
    keys |= {("amplitude", v, t, sign * w, angle, profile)
             for v, t in ((0., 0), (35., 60), (45., 120)) for w in (.12, .2, .3)
             for sign in (-1, 1) for angle in ANGLES for profile in ("constant", "alternating")}
    return keys


def check_rows(rows, stride):
    expected = expected_keys(stride)
    indexed = {}
    prefixes = {}
    groups = {}
    failures = []
    for row in rows:
        key = (row["kind"], float(row["speed"]), int(row["walk_ticks"]),
               float(row["omega"]), float(row["degrees"]), row["profile"])
        if key not in expected or key in indexed:
            raise ValueError(f"unexpected or duplicate case {key}")
        indexed[key] = row
        fingerprint = row["entry_hash"]
        if len(fingerprint) != 16 or any(c not in "0123456789abcdef" for c in fingerprint):
            raise ValueError(f"invalid prefix hash {key}")
        if prefixes.setdefault(key[1:3], fingerprint) != fingerprint:
            raise ValueError(f"unpaired prefix {key}")
        sign = 1 if key[3] > 0 else -1
        wanted = row["expected_group"]
        if not wanted or wanted == "none" or groups.setdefault(sign, wanted) != wanted:
            raise ValueError(f"inconsistent expected group {key}")
        if row["status"] != "ok":
            failures.append((key, row["error"] or "execution error"))
            continue
        minimum = float(row["min_px"])
        angle = float(row["angle_rad"])
        actual_group = row["first_group"]
        counts = [int(row[field]) for field in ("brake_ticks", "prepare_ticks", "yaw_ticks", "recover_ticks", "violations")]
        ok = math.isfinite(minimum) and minimum >= 8 and counts[-1] == 0
        ok &= all(n >= 0 for n in counts) and counts[2] > 0
        ok &= math.isfinite(angle) and abs(angle - sign * math.radians(key[4])) <= 1e-8
        ok &= actual_group == wanted or (key[4] < 180 and actual_group == "none")
        if not ok:
            failures.append((key, f"min={minimum}, angle={angle}, group={actual_group}, counts={counts}"))
    if set(indexed) != expected:
        raise ValueError(f"incomplete motor grid: missing={len(expected - set(indexed))}")
    if len(set(groups.values())) != 2:
        raise ValueError("CW and CCW must select different groups")
    return failures


def check_world(path):
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    names = {r["scenario"] for r in rows}
    expected = WORLD_SCENARIOS
    if not expected <= names or len(names) != len(rows):
        raise ValueError(f"world suite missing/duplicate rows: {expected - names}")
    failures = []
    for row in rows:
        name = row["scenario"]
        minimum = float(row["min_neighbor_clearance_px"])
        efficiency = float(row["efficiency_own"])
        translation = float(row["translation_efficiency_own"])
        ok = (row["status"] == "PASS" and int(row["violations"]) == 0
              and math.isfinite(minimum) and minimum >= 8
              and math.isfinite(efficiency) and 0 <= efficiency <= 1 + 1e-9
              and math.isfinite(translation) and 0 <= translation <= 1 + 1e-9)
        if name in TRANSLATION_REQUIRED:
            ok &= translation >= 0.8
        if name in GOAL_REQUIRED:
            ok &= row["final_state"] == "Arrived"
        if name == "switch_carried":
            ok &= (int(row["frame_delta_ticks"]) == 44
                   and abs(float(row["frame_delta_distance_px"]) - 44 * (100 / 60)) <= 1e-6
                   and int(row["surface_switches"]) == 1 and int(row["release_events"]) == 0)
        if not ok:
            failures.append((name, f"status={row['status']}, violations={row['violations']}, "
                                   f"clearance={minimum}, own_efficiency={efficiency}, "
                                   f"translation_efficiency={translation}, final={row['final_state']}"))
    return failures


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--stride", type=int, required=True)
    parser.add_argument("--world", type=Path)
    args = parser.parse_args()
    with (args.out / "motor_probe.csv").open(newline="", encoding="utf-8") as f:
        failures = check_rows(csv.DictReader(f), args.stride)
    total = len(expected_keys(args.stride))
    lines = [f"motor cases: {total - len(failures)}/{total} passed, stride={args.stride}"]
    if args.world is not None:
        world_failures = check_world(args.world)
        lines.append(f"world failures: {len(world_failures)}")
        failures.extend(world_failures)
    lines.extend(f"FAIL {key}: {why}" for key, why in failures)
    (args.out / "motor_gate.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines[:2]))
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
