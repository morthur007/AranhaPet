#!/usr/bin/env python3
"""Independent checks and actual replays for the isolated Phidippus Run ladder."""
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

SPEEDS = (2.4, 3.0, 3.4)
ADMITTED = {"IMPROVED", "REFERENCE_RETAINED", "NEW_CERTIFIED_POINT"}


def report(root):
    base = root / "phidippus_regius" / "ascending"
    errors = []
    rows = []
    blocks = []
    brake_mode = "UNKNOWN"
    try:
        profile = key_values(base / "profile.txt")
        brake_mode = profile["brake_mode"]
        metadata = key_values(root / "metadata.txt")
        if brake_mode not in {"fixed", "scaled"} or metadata.get(
                "ARANHAPET_H4_A5_ASCENDING_BRAKE") != brake_mode:
            raise ValueError("brake mode mismatch")
        for key, expected in {"dt_s": 1 / 60, "body_length_u": 164,
                              "rate_factor": 2, "swing_min_s": 4 / 60,
                              "max_foot_speed_u_s": 1800,
                              "max_segment_rate_deg_s": 1440,
                              "accel_u_s2": 147.6, "baseline_decel_u_s2": 4723.2}.items():
            if not near(float(profile[key]), expected):
                raise ValueError(f"profile mismatch: {key}")
        points = read_rows(base / "points.tsv")
        if len(points) != len(SPEEDS):
            errors.append(f"expected 3 points, found {len(points)}")
    except (OSError, ValueError, KeyError) as exc:
        errors.append(str(exc))
        points = []
    for index, speed in enumerate(SPEEDS):
        directory = base / f"speed-{index:02}"
        point = points[index] if index < len(points) else {}
        status = point.get("status", "NOT_RUN")
        peak = foot = segment = cycle = freq = "-"
        verdict = "INCOMPLETE"
        decel = "-"
        try:
            brake = key_values(directory / "brake.txt")
            expected = (speed if brake_mode == "scaled" else SPEEDS[0]) * 164 * 60 / 5
            decel = float(brake["decel_u_s2"])
            if brake["brake_mode"] != brake_mode or not near(decel, expected):
                raise ValueError("rung brake mismatch")
            # Check the actual limits serialized by the Rust auditor, not just the manifest.
            presets = sorted(directory.glob("*/preset.ron"))
            for preset in presets:
                match = re.search(r"\bdecel_u_s2:\s*([^,\s]+)", preset.read_text())
                if match is None or not near(float(match.group(1)), decel):
                    raise ValueError(f"preset brake mismatch: {preset}")
            if not near(float(point["requested_bl_s"]), speed) or point["pace"] != "run":
                raise ValueError("wrong rung")
            selected = (directory / "selected.txt").read_text().strip()
            if status in ADMITTED:
                if selected != point["selected"] or not (directory / "selected.ron").is_file():
                    raise ValueError("missing selected certificate")
                if directory / selected / "preset.ron" not in presets:
                    raise ValueError("missing selected preset brake evidence")
                if not trace_pass(directory / "walk.tsv"):
                    raise ValueError("missing PASS trace")
                peak, foot, segment = measure_rates(directory / "walk.tsv", 164.0, speed)
                cycle = float(point["cycle_bl"])
                if (not math.isfinite(cycle) or cycle <= 0 or foot > 1800 + 1e-5
                        or segment > 1440 + 1e-5 or int(point["min_complete_cycles"]) < 5
                        or float(point["min_preview_reach_u"]) < 8):
                    raise ValueError("independent rate/cycle/reach gate failed")
                freq = speed / cycle
                verdict = "CERTIFIED_SAMPLED"
            elif status == "NO_CERTIFIED_POINT" and selected == "REVIEW_REQUIRED":
                verdict = "NO_CERTIFIED_POINT"
            else:
                raise ValueError(f"unexpected status {status}")
        except (OSError, ValueError, KeyError, IndexError) as exc:
            errors.append(f"{speed} BL/s: {exc}")
        reasons = Counter()
        if (directory / "proxy-search.tsv").is_file():
            proxy = read_rows(directory / "proxy-search.tsv")
            reasons.update(r["reason"] for r in proxy if r["eligible"] == "false")
        eligible = "-"
        if (directory / "proxy-search.tsv").is_file():
            eligible = sum(r["eligible"] == "true" for r in proxy)
        rows.append((speed, verdict, status, peak, cycle, freq, foot, segment,
                     point.get("min_preview_reach_u", "-"), eligible,
                     repr(reasons.most_common(5)), brake_mode, decel))
        links = []
        for case in [directory, *sorted(p for p in directory.glob("*") if p.is_dir())]:
            rejected = case / "rejected.txt"
            trace = case / "walk.tsv"
            reason = rejected.read_text().strip() if rejected.is_file() else ""
            href = ""
            if trace.is_file():
                try:
                    back = os.path.relpath(root / "index.html", case)
                    _, data = render_replay(case, errors, back=back)
                    walk = data["scenarios"]["walk"]
                    first = next((f for f in walk["frames"] if f["status"] != "ok" or f["gate_error"]), None)
                    reason += f" | {walk['status']}: {walk['reason']}"
                    if first is not None:
                        reason += f" | tick {first['tick']}: {first['gate_error'] or first['reason']}"
                    href = f'<a href="{html.escape((case / "replay.html").relative_to(root).as_posix())}">replay</a>'
                except (OSError, ValueError, IndexError, KeyError) as exc:
                    errors.append(f"{case}: {exc}")
            if href or reason:
                links.append(f'<li>{html.escape(case.name)} {href}: {html.escape(reason)}</li>')
        for filename in ("proxy-search.tsv", "audit.tsv"):
            path = directory / filename
            if path.exists():
                links.append(f'<li><a href="{path.relative_to(root).as_posix()}">{filename}</a></li>')
        blocks.append(f'<h2>{speed:g} BL/s — {verdict}</h2><p>Freio: {html.escape(brake_mode)}, {decel} u/s²</p><p>Proxy: {html.escape(str(reasons.most_common(5)))}</p><ul>{"".join(links)}</ul>')
    with (root / "ascending-scorecard.tsv").open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(("target_bl_s", "verdict", "rust_status", "peak_bl_s", "cycle_bl",
                         "frequency_hz", "peak_foot_u_s", "peak_segment_deg_s",
                         "min_preview_reach_u", "proxy_eligible", "proxy_rejection_reasons",
                         "brake_mode", "decel_u_s2"))
        writer.writerows(rows)
    page = '''<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<title>H4 A5 — escada ascendente</title><style>body{background:#10161e;color:#e8eef5;font:15px system-ui;margin:30px}a{color:#91c9ff}td,th{padding:8px;border-bottom:1px solid #40505c;text-align:left}</style>
<h1>Phidippus regius — Run 2,4 / 3,0 / 3,4 BL/s</h1>
<p>Resultados amostrados; nenhuma promoção para A6. A ausência de certificado não prova impossibilidade.</p>
<p><a href="ascending-scorecard.tsv">Scorecard</a> · <a href="dynamic.log">Log Rust</a></p>'''
    page += f"<p>Modo de frenagem: {html.escape(brake_mode)}</p>"
    page += "".join(blocks) + "<h2>Erros de execução/relatório</h2><pre>" + html.escape("\n".join(errors)) + "</pre>"
    (root / "index.html").write_text(page, encoding="utf-8")
    for row in rows:
        print(*row[:9], sep="\t")
    for error in errors:
        print(error, file=sys.stderr)
    # A failed control invalidates comparisons, even if higher points pass.
    return not errors and rows[0][1] == "CERTIFIED_SAMPLED"


if __name__ == "__main__":
    sys.exit(0 if report(Path(sys.argv[1])) else 1)
