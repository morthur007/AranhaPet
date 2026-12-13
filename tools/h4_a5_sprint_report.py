#!/usr/bin/env python3
"""Independent exact-speed/rate check and real trace replays for A5 sprint."""
import csv
import html
import math
import os
import re
import sys
from collections import Counter
from pathlib import Path

from h24_replay import render_replay
from h4_a5_report import key_values, measure_rates, near, read_rows, trace_pass

STUDIES = {
    "phidippus_regius": (120, 4, (2.4, 3.0, 3.4)),
    "trochosa_ruricola": (240, 8, (3.0, 6.0, 10.0, 13.8)),
    "latrodectus_occidentalis": (120, 4, (1.5, 3.0, 4.0, 5.22)),
}
ADMITTED = {"IMPROVED", "REFERENCE_RETAINED", "NEW_CERTIFIED_POINT"}


def report(root, name):
    hz, factor, speeds = STUDIES[name]
    base = root / name / "sprint"
    errors, rows, blocks = [], [], []
    accel_time = float("nan")
    try:
        profile = key_values(base / "profile.txt")
        accel_time = float(profile["accel_time_s"])
        if not 0.1 <= accel_time <= 0.3:
            raise ValueError("invalid acceleration time")
        for key, expected in {"revision": 3, "hz": hz, "dt_s": 1/hz,
                              "body_length_u": 164, "base_rate_factor": factor,
                              "brake_ticks": 5, "brake_time_s": 5/hz,
                              "recovery_ticks": 5*hz}.items():
            if not near(float(profile[key]), expected):
                raise ValueError(f"profile mismatch: {key}")
        points = read_rows(base / "points.tsv")
        if len(points) != len(speeds):
            raise ValueError("missing/excess points")
    except (OSError, ValueError, KeyError) as exc:
        errors.append(str(exc))
        points = []
    for index, speed in enumerate(speeds):
        directory = base / f"speed-{index:02}"
        point = points[index] if index < len(points) else {}
        status = point.get("status", "NOT_RUN")
        verdict = "INCOMPLETE"
        peak = foot = segment = cycle = freq = ramp = "-"
        attempted_peak = 0.0
        rung_factor, swing_ticks = (10, 3) if name == "trochosa_ruricola" and speed > 10 else (factor, 4)
        eligible = 0
        reasons = Counter()
        failures = Counter()
        links = []
        try:
            rung = key_values(directory / "brake.txt")
            decel = float(rung["decel_u_s2"])
            for key, expected in {"decel_u_s2": speed*164*hz/5,
                                  "accel_u_s2": speed*164/accel_time,
                                  "accel_time_s": accel_time,
                                  "rate_factor": rung_factor,
                                  "swing_min_ticks": swing_ticks,
                                  "swing_min_s": swing_ticks/hz,
                                  "max_foot_speed_u_s": 900*rung_factor,
                                  "max_segment_rate_deg_s": 720*rung_factor}.items():
                if not near(float(rung[key]), expected):
                    raise ValueError(f"rung profile mismatch: {key}")
            if point["pace"] != "run" or not near(float(point["requested_bl_s"]), speed):
                raise ValueError("wrong rung")
            chosen = (directory / "selected.txt").read_text().strip()
            if status in ADMITTED:
                if chosen != point["selected"] or not (directory / "selected.ron").is_file():
                    raise ValueError("missing selection")
                preset = (directory / chosen / "preset.ron").read_text()
                for key, value in {"schema": 3, "speed_bl_s": speed,
                                   "decel_u_s2": decel, "accel_u_s2": speed*164/accel_time,
                                   "rate_factor": rung_factor,
                                   "swing_min_s": swing_ticks/hz,
                                   "max_foot_speed_u_s": 900*rung_factor,
                                   "max_segment_rate_deg_s": 720*rung_factor,
                                   "hard_reach_u": 8, "hard_gap_u": 6}.items():
                    match = re.search(r"\b" + key + r":\s*([^,\s]+)", preset)
                    if match is None or not near(float(match.group(1)), value):
                        raise ValueError(f"preset mismatch: {key}")
                if not trace_pass(directory / "walk.tsv"):
                    raise ValueError("missing PASS trace")
                # Existing helper computes finite differences at 60 Hz.
                # Body speed is already recorded in u/s; only the derived
                # foot and segment rates need clock conversion.
                peak, foot60, segment60 = measure_rates(directory / "walk.tsv", 164, speed)
                foot, segment = foot60 * hz/60, segment60 * hz/60
                cycle = float(point["cycle_bl"])
                with (directory / "walk.tsv").open() as trace:
                    ramp = next((int(f[1])/hz for line in trace if line.startswith("F\t")
                                 and (f := line.split("\t"))[2] == "ok"
                                 and near(float(f[7])/164, speed)), None)
                if ramp is None or abs(ramp-accel_time) > 1/hz+1e-6:
                    raise ValueError("actual ramp does not track commanded acceleration")
                if (not math.isfinite(cycle) or cycle <= 0 or foot > 900*rung_factor+1e-5
                        or segment > 720*rung_factor+1e-5 or int(point["min_complete_cycles"]) < 5
                        or float(point["min_preview_reach_u"]) < 8):
                    raise ValueError("independent rate/cycle/reach gate failed")
                freq = speed/cycle
                verdict = "CERTIFIED_SAMPLED"
            elif status == "NO_CERTIFIED_POINT" and chosen == "REVIEW_REQUIRED":
                verdict = status
            else:
                raise ValueError(f"unexpected status {status}")
            proxy = read_rows(directory / "proxy-search.tsv")
            if not proxy:
                raise ValueError("empty proxy log")
            eligible = sum(r["eligible"] == "true" for r in proxy)
            reasons.update(r["reason"] for r in proxy if r["eligible"] == "false")
        except (OSError, ValueError, KeyError, IndexError) as exc:
            errors.append(f"{speed}: {exc}")
            verdict = "INCOMPLETE"
        for case in [directory, *sorted(p for p in directory.glob("*") if p.is_dir())]:
            reason = (case / "rejected.txt").read_text().strip() if (case / "rejected.txt").is_file() else ""
            href = ""
            if (case / "walk.tsv").is_file():
                try:
                    _, data = render_replay(case, errors, back=os.path.relpath(root / "index.html", case), hz=hz)
                    walk = data["scenarios"]["walk"]
                    reason += f" | {walk['status']}: {walk['reason']}"
                    attempted_peak = max(attempted_peak, max(
                        (f["body"][3]/164 for f in walk["frames"]
                         if f["status"] == "ok" and f["body"][3] is not None), default=0.0))
                    if case != directory and walk["status"] != "PASS":
                        failures[walk["reason"].split(":", 1)[0]] += 1
                    href = f'<a href="{(case / "replay.html").relative_to(root).as_posix()}">replay</a>'
                except (OSError, ValueError, KeyError, IndexError) as exc:
                    errors.append(f"{case}: {exc}")
            if href or reason:
                links.append(f"<li>{html.escape(case.name)} {href}: {html.escape(reason)}</li>")
        for filename in ("proxy-search.tsv", "audit.tsv", "audit-throughput.txt", "search-base.txt", "brake.txt"):
            path = directory / filename
            if path.is_file():
                links.append(f'<li><a href="{path.relative_to(root).as_posix()}">{filename}</a></li>')
        rows.append((name, speed, hz, rung_factor, verdict, status, peak, cycle, freq, foot,
                     segment, point.get("min_preview_reach_u", "-"), eligible, repr(reasons.most_common(5)),
                     attempted_peak, accel_time, ramp, swing_ticks, repr(failures.most_common(5))))
        blocks.append(f"<h2>{speed:g} BL/s — {verdict}</h2><ul>{''.join(links)}</ul>")
    with (root / "sprint-scorecard.tsv").open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(("species", "target_bl_s", "hz", "rate_factor", "verdict", "rust_status",
                         "peak_bl_s", "cycle_bl", "frequency_hz", "peak_foot_u_s", "peak_segment_deg_s",
                         "min_preview_reach_u", "proxy_eligible", "proxy_rejection_reasons",
                         "attempted_peak_bl_s", "commanded_accel_time_s", "actual_accel_time_s",
                         "swing_min_ticks", "audit_failure_reasons"))
        writer.writerows(rows)
    (root / "index.html").write_text(
        '<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>A5 Sprint</title>'
        '<style>body{background:#10161e;color:#e8eef5;font:15px system-ui;margin:30px}a{color:#91c9ff}</style>'
        f'<h1>{html.escape(name)} — {hz} Hz / R3</h1>'
        '<p>Experimento offline, sem promoção A6.</p><a href="sprint-scorecard.tsv">Scorecard</a> · '
        '<a href="dynamic.log">Log Rust</a>' + ''.join(blocks)
        + '<h2>Erros</h2><pre>' + html.escape("\n".join(errors)) + '</pre></html>', encoding="utf-8")
    for row in rows:
        print(*row[:13], sep="\t")
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        return 2
    return 0 if rows[-1][4] == "CERTIFIED_SAMPLED" else 1


if __name__ == "__main__":
    sys.exit(report(Path(sys.argv[1]), sys.argv[2]))
