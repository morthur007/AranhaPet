"""Check the paired Stage 2.1 experiment. Never publish a runtime table."""
import argparse
import csv
import itertools
import math
from pathlib import Path

RATES = (0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3, 0.32, 0.34, 0.36, 0.38, 0.4, 0.5, 0.6, 0.8, 1.0, 1.2)
MODES = ("legacy", "settled", "preferred", "precise", "strict")
PREFERRED_MODES = ("preferred", "precise", "strict")
PRECISE_MODES = ("precise", "strict")
TRANSITIONS = ("cancel_before_swing", "cancel_during_swing", "reverse_during_swing",
               "walk_after_interrupt", "walk_after_half_turn")
TRANSITION_RATES = RATES[6:]


def expected_keys(stride):
    if not 0 < stride <= 120 or 120 % stride:
        raise ValueError("stride must be a positive divisor of 120")
    starts = {(0., 0), (45., 120)} | set(itertools.product((15., 25., 35., 45.), range(60, 181, stride)))
    return {(v, ticks, sign * rate, mode) for v, ticks in starts
            for rate in RATES for sign in (-1, 1) for mode in MODES}


def index_rows(rows, stride):
    indexed = {}
    for row in rows:
        key = float(row["speed"]), int(row["walk_ticks"]), float(row["omega"]), row["mode"]
        if key in indexed:
            raise ValueError(f"duplicate case: {key}")
        if row["status"] not in ("ok", "error"):
            raise ValueError(f"invalid status: {key}")
        if row["status"] == "ok":
            for field in ("min_px", "prefix_min_px", "yaw_min_px", "recover_min_px",
                          "entry_home_error", "prepared_home_error", "t90_total_s", "t180_total_s"):
                value = float(row[field])
                if not math.isfinite(value) or value < 0:
                    raise ValueError(f"invalid {field}: {key}")
            if row["mode"] in PRECISE_MODES:
                tolerance = float(row["prepare_tolerance_px"])
                if not math.isfinite(tolerance) or not 0 < tolerance <= 1e-9:
                    raise ValueError(f"invalid precise preparation tolerance: {key}")
            if row["prepare_min_px"]:
                value = float(row["prepare_min_px"])
                if not math.isfinite(value) or value < 0:
                    raise ValueError(f"invalid prepare_min_px: {key}")
            minima = [float(row[f]) for f in ("prefix_min_px", "yaw_min_px", "recover_min_px")]
            if row["prepare_min_px"]:
                minima.append(float(row["prepare_min_px"]))
            if abs(min(minima) - float(row["min_px"])) > 1e-8:
                raise ValueError(f"inconsistent minimum: {key}")
            if any(int(row[f]) < 0 for f in ("violations", "prepare_ticks", "turn_ticks", "recover_ticks")):
                raise ValueError(f"invalid count: {key}")
            if not 0 < float(row["t90_total_s"]) < float(row["t180_total_s"]):
                raise ValueError(f"invalid turn time: {key}")
            if any(row[f] not in ("true", "false") for f in ("entry_settled", "prepared_settled")):
                raise ValueError(f"invalid posture flag: {key}")
        indexed[key] = row
    expected = expected_keys(stride)
    if set(indexed) != expected:
        raise ValueError(f"incomplete grid: missing={len(expected - set(indexed))}, extra={len(set(indexed) - expected)}")
    # The prefix must be identical across directions, rates and interventions.
    prefixes = {}
    for (v, ticks, _, _), row in indexed.items():
        entry_tick = int(row["entry_tick"])
        entry_hash = row["entry_hash"]
        if entry_tick < ticks or len(entry_hash) != 16 or any(c not in "0123456789abcdef" for c in entry_hash):
            raise ValueError(f"invalid entry fingerprint: {(v, ticks)}")
        if prefixes.setdefault((v, ticks), (entry_tick, entry_hash)) != (entry_tick, entry_hash):
            raise ValueError(f"unpaired entry state: {(v, ticks)}")
    return indexed


def safe(row, margin=8.0):
    if row["status"] != "ok" or int(row["violations"]) or float(row["min_px"]) < margin:
        return False
    if row["mode"] != "legacy" and row["prepared_settled"] != "true":
        return False
    if row["mode"] in PREFERRED_MODES and (row["preferred_group"] == "none" or
                                           row["preferred_group"] != row["first_yaw_active_group"]):
        return False
    if row["mode"] in PRECISE_MODES:
        tolerance = float(row["prepare_tolerance_px"])
        if not 0 < tolerance <= 1e-9 or float(row["prepared_home_error"]) > tolerance:
            return False
    return True


def envelope(cases):
    accepted = None
    for rate in RATES:
        selected = [r for r in cases if abs(float(r["omega"])) == rate]
        if not selected or not all(safe(r) for r in selected):
            break
        accepted = rate
    return accepted


def report(indexed, out, stride):
    rows = list(indexed.values())
    lines = ["# Stage 2.1 — paired turn experiment", "",
             f"Cases: {len(rows)}; pre-walk duration stride: {stride} ticks.",
             "Limits below are candidates only for sampled initial states, a 180° turn and recovery.",
             "No navigation table is generated or installed.", "",
             "| Mode | Errors | Physically unsafe | ≥8 px and policy OK |", "|---|---:|---:|---:|"]
    for mode in MODES:
        subset = [r for r in rows if r["mode"] == mode]
        errors = sum(r["status"] != "ok" for r in subset)
        unsafe = sum(r["status"] == "ok" and (int(r["violations"]) > 0 or float(r["min_px"]) < 6) for r in subset)
        lines.append(f"| {mode} | {errors} | {unsafe} | {sum(safe(r) for r in subset)} / {len(subset)} |")
    lines += ["", "## Conservative sampled envelopes", "", "| Mode | Condition | CW | CCW |", "|---|---|---:|---:|"]
    with (out / "turn_candidates.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["mode", "condition", "direction", "candidate_rad_s", "worst_t180_total_s", "cases_at_candidate"])
        for mode in MODES:
            for label, predicate in [("rest", lambda r: int(r["walk_ticks"]) == 0),
                                     ("post_brake", lambda r: int(r["walk_ticks"]) > 0),
                                     ("all", lambda r: True)]:
                values = []
                for direction, sign in (("cw", 1), ("ccw", -1)):
                    cases = [r for r in rows if r["mode"] == mode and predicate(r) and sign * float(r["omega"]) > 0]
                    rate = envelope(cases)
                    matched = [r for r in cases if rate is not None and abs(float(r["omega"])) == rate]
                    worst = max((float(r["t180_total_s"]) for r in matched), default=None)
                    writer.writerow([mode, label, direction, "" if rate is None else rate,
                                     "" if worst is None else f"{worst:.6f}", len(matched)])
                    values.append("none" if rate is None else f"{rate:.2f}")
                lines.append(f"| {mode} | {label} | {values[0]} | {values[1]} |")
    with (out / "turn_paired.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["speed", "walk_ticks", "omega", "legacy_min", "settled_min", "preferred_min",
                         "precise_min", "strict_min", "settle_gain_px", "preference_gain_px",
                         "precision_gain_px", "strict_gain_px", "preferred_safe", "precise_safe", "strict_safe"])
        for v, ticks, omega, mode in sorted(indexed):
            if mode != "legacy":
                continue
            cases = [indexed[v, ticks, omega, m] for m in MODES]
            minima = [float(r["min_px"]) if r["status"] == "ok" else None for r in cases]
            a, b, c, d, e = minima
            def gain(old, new):
                return None if old is None or new is None else new - old
            writer.writerow([v, ticks, omega, a, b, c, d, e, gain(a, b), gain(b, c),
                             gain(c, d), gain(d, e), *[safe(r) for r in cases[2:]]])
    lines += ["", "A row with a timeout/error or wrong selected group cannot certify a rate.",
              "The prefix includes every tested smaller rate; gaps are not interpolated.",
              "Inspect turn_paired.csv for per-state causal comparisons. Interrupted turns are reported separately; moving curves and navigation are not tested here."]
    # Exploratory high-rate failures are useful data, not missing execution.
    # The 0.30 target is accepted only if every tested smaller rate passes.
    target = [r for r in rows if r["mode"] == "strict" and abs(float(r["omega"])) <= 0.3]
    target_ok = all(safe(r) for r in target)
    lines += ["", f"Strict target <= 0.30: {sum(safe(r) for r in target)}/{len(target)} passed."]
    (out / "turn_report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return int(not target_ok)



def transition_report(rows, indexed, out):
    expected = {(v, t, sign * w, kind) for v, t in ((0., 0), (35., 60), (45., 120))
                for w in TRANSITION_RATES for sign in (-1, 1) for kind in TRANSITIONS}
    found = {}
    for row in rows:
        key = float(row["speed"]), int(row["walk_ticks"]), float(row["omega"]), row["transition"]
        if key in found:
            raise ValueError(f"duplicate transition: {key}")
        if key not in expected or row["status"] not in ("ok", "error"):
            raise ValueError(f"invalid transition: {key}")
        v, ticks, omega, kind = key
        if row["entry_hash"] != indexed[v, ticks, omega, "strict"]["entry_hash"]:
            raise ValueError(f"transition prefix mismatch: {key}")
        ok = False
        if row["status"] == "ok":
            for field in ("min_px", "resume_distance_px", "angle_rad", "reverse_angle_rad"):
                if not math.isfinite(float(row[field])):
                    raise ValueError(f"nonfinite transition {field}: {key}")
            angle = float(row["angle_rad"])
            reverse = float(row["reverse_angle_rad"])
            wanted = indexed[v, ticks, omega, "strict"]["preferred_group"]
            # Config is data-driven. The strict baseline might have errored
            # before reporting the wanted group; then use the known direction
            # mapping only via a successful paired case, or fail certification.
            other = indexed[v, ticks, -omega, "strict"]["preferred_group"]
            walk = kind.startswith("walk_")
            before = kind == "cancel_before_swing"
            during = kind in ("cancel_during_swing", "reverse_during_swing", "walk_after_interrupt")
            policy = (row["first_group"] == "none" if before else bool(wanted) and row["first_group"] == wanted)
            policy &= (row["active_at_stop"] == "false" if before else
                       row["active_at_stop"] == "true" if during else
                       row["active_at_stop"] in ("true", "false"))
            policy &= angle * omega > 0
            if before:
                policy &= abs(angle - omega / 60) <= 1e-8
            if kind == "walk_after_half_turn":
                policy &= abs(abs(angle) - math.pi) <= 1e-8
            if kind == "reverse_during_swing":
                policy &= reverse * omega < 0 and abs(abs(reverse) - math.pi / 2) <= 1e-8
                policy &= bool(other) and row["reverse_group"] == other
            else:
                policy &= abs(reverse) <= 1e-10 and row["reverse_group"] == "none"
            policy &= (int(row["resume_ticks"]) == 120 and float(row["resume_distance_px"]) > 0 if walk
                       else int(row["resume_ticks"]) == 0 and float(row["resume_distance_px"]) == 0)
            ok = bool(policy and int(row["violations"]) == 0 and float(row["min_px"]) >= 8)
        found[key] = ok
    if found.keys() != expected:
        raise ValueError(f"incomplete transitions: missing={len(expected - found.keys())}")
    with (out / "turn_transition_summary.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["transition", "omega", "passed", "total"])
        for kind in TRANSITIONS:
            for w in TRANSITION_RATES:
                for sign in (-1, 1):
                    values = [ok for (v, t, rate, k), ok in found.items() if rate == sign*w and k == kind]
                    writer.writerow([kind, sign*w, sum(values), len(values)])
    target = [ok for (v, t, w, k), ok in found.items() if abs(w) <= 0.3]
    print(f"transition grid: {len(found)} cases; target <=0.30: {sum(target)}/{len(target)} passed")
    return int(not all(target))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--stride", type=int, default=10)
    args = parser.parse_args()
    with (args.out / "turn_probe.csv").open(newline="", encoding="utf-8") as f:
        indexed = index_rows(csv.DictReader(f), args.stride)
    target_failed = report(indexed, args.out, args.stride)
    errors = sum(r["status"] != "ok" for r in indexed.values())
    print(f"complete paired grid: {len(indexed)} cases; execution errors: {errors}; strict <=0.30 target failed: {bool(target_failed)}")
    with (args.out / "turn_transitions.csv").open(newline="", encoding="utf-8") as f:
        transition_failed = transition_report(csv.DictReader(f), indexed, args.out)
    return int(bool(target_failed or transition_failed))


if __name__ == "__main__":
    raise SystemExit(main())
