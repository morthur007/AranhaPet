"""Check the paired Stage 2.1 experiment. Never publish a runtime table."""
import argparse
import csv
import itertools
import math
from pathlib import Path

RATES = (0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3)
MODES = ("legacy", "settled", "preferred")


def expected_keys(stride):
    if not 0 < stride <= 120 or 120 % stride:
        raise ValueError("stride must be a positive divisor of 120")
    starts = [(0., 0)] + list(itertools.product((15., 25., 35., 45.), range(60, 181, stride)))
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
    if row["mode"] == "preferred" and (row["preferred_group"] == "none" or
                                        row["preferred_group"] != row["first_yaw_active_group"]):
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
                         "settle_gain_px", "preference_gain_px", "preferred_safe"])
        for v, ticks, omega, mode in sorted(indexed):
            if mode != "legacy":
                continue
            cases = [indexed[v, ticks, omega, m] for m in MODES]
            minima = [float(r["min_px"]) if r["status"] == "ok" else None for r in cases]
            a, b, c = minima
            writer.writerow([v, ticks, omega, a, b, c, None if a is None or b is None else b-a,
                             None if b is None or c is None else c-b, safe(cases[2])])
    lines += ["", "A row with a timeout/error or wrong selected group cannot certify a rate.",
              "The prefix includes every tested smaller rate; gaps are not interpolated.",
              "Inspect turn_paired.csv for per-state causal comparisons. The experiment does not test interrupted turns, moving curves or navigation integration."]
    (out / "turn_report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return sum(r["status"] != "ok" for r in rows)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--stride", type=int, default=10)
    args = parser.parse_args()
    with (args.out / "turn_probe.csv").open(newline="", encoding="utf-8") as f:
        indexed = index_rows(csv.DictReader(f), args.stride)
    errors = report(indexed, args.out, args.stride)
    print(f"complete paired grid: {len(indexed)} cases; execution errors: {errors}")
    return int(errors > 0)


if __name__ == "__main__":
    raise SystemExit(main())
