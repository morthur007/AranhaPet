#!/usr/bin/env python3
"""Check the Rust A5 certificates and render selected/failed actual replays.
No training, scoring, or alternative simulation is performed here.
"""

import argparse
import csv
import hashlib
import html
import math
import re
import shutil
from pathlib import Path

SPECIES = ("phidippus_regius", "trochosa_ruricola", "latrodectus_occidentalis")
PACES = ("creep", "walk", "run")
ADMITTED = {"IMPROVED", "REFERENCE_RETAINED", "NEW_CERTIFIED_POINT"}


def read_rows(path):
    with path.open(newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def trace_pass(path):
    terminal = []
    with path.open() as f:
        for line in f:
            if line.startswith("S\t"):
                terminal.append(line.rstrip("\n").split("\t")[1])
    return terminal == ["PASS"]



SPEED_LADDERS = {
    "phidippus_regius": ((0.09,), (0.54, 0.45, 0.36), (2.40, 1.80, 1.35)),
    "trochosa_ruricola": ((0.09,), (0.75, 0.60, 0.45), (3.00, 2.44, 1.80, 1.50, 1.35)),
    "latrodectus_occidentalis": ((0.06,), (0.36, 0.30, 0.24), (1.50, 1.125, 0.90)),
}


def key_values(path):
    return dict(line.split("=", 1) for line in path.read_text().splitlines() if "=" in line)


def near(a, b):
    return math.isfinite(a) and math.isfinite(b) and abs(a - b) <= 1e-6


def measure_rates(path, length, speed):
    """Independent rates from every actual F/L record, at the real 60 Hz."""
    previous = {}
    current = {}
    tick = None
    peak_foot = peak_segment = peak_body = 0.0
    steady = 0
    for line in path.read_text().splitlines():
        fields = line.split("\t")
        if fields[0] == "F":
            if tick is not None:
                if len(current) != 8:
                    raise ValueError("incomplete actual frame")
                previous = current
            new_tick = int(fields[1])
            if fields[2] != "ok" or (tick is not None and new_tick != tick + 1):
                raise ValueError("rejected or nonconsecutive actual frame")
            tick = new_tick
            current = {}
            v = float(fields[7]) / length
            if not math.isfinite(v) or v < -1e-6 or v > speed + 1e-6:
                raise ValueError("actual body speed outside commanded range")
            peak_body = max(peak_body, v)
            steady += int(fields[13].startswith("Walk") and near(v, speed))
        elif fields[0] == "L":
            if tick is None or len(fields) != 34 or fields[3] != "1":
                raise ValueError("invalid actual leg record")
            name = fields[1]
            if name in current:
                raise ValueError("duplicate leg in actual frame")
            foot = tuple(map(float, fields[4:7]))
            xyz = tuple(map(float, fields[10:34]))
            if not all(map(math.isfinite, foot + xyz)):
                raise ValueError("nonfinite geometry")
            joints = tuple(xyz[i:i+3] for i in range(0, 24, 3))
            current[name] = (foot, joints)
            if previous:
                old_foot, old_joints = previous[name]
                peak_foot = max(peak_foot, 60.0 * math.dist(foot, old_foot))
                for j in range(7):
                    a = tuple(old_joints[j+1][k] - old_joints[j][k] for k in range(3))
                    b = tuple(joints[j+1][k] - joints[j][k] for k in range(3))
                    cross = (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
                    dot = sum(x*y for x, y in zip(a, b, strict=True))
                    peak_segment = max(peak_segment, 60.0 * math.degrees(math.atan2(math.hypot(*cross), dot)))
    if tick is None or len(current) != 8 or not near(peak_body, speed) or steady < 5:
        raise ValueError("missing actual target-speed motion")
    return peak_body, peak_foot, peak_segment


def speed_study(root):
    metadata = key_values(root / "metadata.txt")
    mode = metadata.get("ARANHAPET_H4_A5_SPEED_PROFILE")
    if mode not in {"strict", "expanded"}:
        raise ValueError("missing/invalid speed study mode")
    factor = 1.0 if mode == "strict" else 2.0
    output = []
    speeds = {}
    failures = []
    for name in SPECIES:
        base = root / name
        profile = key_values(base / "a5-speed-profile.txt")
        foot_cap = float(profile["max_foot_speed_u_s"])
        rate_cap = float(profile["max_segment_rate_deg_s"])
        if not (near(float(profile["rate_factor"]), factor)
                and near(foot_cap, 900.0 * factor)
                and near(rate_cap, 720.0 * factor)
                and near(float(profile["swing_min_s"]), 4.0 / 60.0)):
            raise ValueError(f"{name}: unexpected timing/rate profile")
        points = read_rows(base / "a5-points.tsv")
        attempts = read_rows(base / "a5-speed-attempts.tsv")
        if len(points) != 3 or sorted(r["pace"] for r in points) != sorted(PACES):
            raise ValueError(f"{name}: missing/duplicate pace")
        if any(r["pace"] not in PACES for r in attempts):
            raise ValueError(f"{name}: unexpected attempt pace")
        admitted = []
        for pace, ladder in zip(PACES, SPEED_LADDERS[name], strict=True):
            try:
                row = next(r for r in points if r["pace"] == pace)
                trials = [r for r in attempts if r["pace"] == pace]
                if not 1 <= len(trials) <= len(ladder):
                    raise ValueError(f"{name}/{pace}: missing/excess attempts")
                for index, (trial, planned) in enumerate(zip(trials, ladder)):
                    if not near(float(trial["target_bl_s"]), ladder[0]) or not near(float(trial["attempt_bl_s"]), planned):
                        raise ValueError(f"{name}/{pace}: ladder changed")
                    expected = "CERTIFIED" if index == len(trials)-1 else "REJECTED"
                    if trial["status"] != expected:
                        raise ValueError(f"{name}/{pace}: no certificate or non-descending selection")
                    expected_path = f"stride-calibration/{pace}" if expected == "CERTIFIED" else f"speed-attempts/{pace}/speed-{index:02}"
                    selected_file = base / expected_path / "selected.txt"
                    if trial["path"] != expected_path or not selected_file.is_file():
                        raise ValueError(f"{name}/{pace}: missing attempt evidence")
                    if expected == "REJECTED" and selected_file.read_text().strip() != "REVIEW_REQUIRED":
                        raise ValueError(f"{name}/{pace}: contradictory rejected attempt")
                speed = float(row["requested_bl_s"])
                if not near(speed, float(trials[-1]["attempt_bl_s"])):
                    raise ValueError(f"{name}/{pace}: selected speed changed")
                directory = base / "stride-calibration" / pace
                rig = (directory / "rig.tsv").read_text().splitlines()[0].split("\t")
                length = float(rig[2])
                if not near(length, 164.0):
                    raise ValueError(f"{name}/{pace}: canonical body length changed")
                peak, foot, segment = measure_rates(directory / "walk.tsv", length, speed)
                if foot > foot_cap + 1e-5 or segment > rate_cap + 1e-5:
                    raise ValueError(f"{name}/{pace}: rate limit exceeded")
                cycle = float(row["cycle_bl"])
                if not math.isfinite(cycle) or cycle <= 0.0:
                    raise ValueError(f"{name}/{pace}: invalid measured cycle")
                verdict = "TARGET_PASS" if near(speed, ladder[0]) else "DERATED"
                output.append((name, pace, mode, ladder[0], speed, verdict,
                               peak, cycle, speed/cycle, foot, foot_cap, segment, rate_cap))
                admitted.append(speed)
            except (OSError, ValueError, KeyError, IndexError) as error:
                failures.append(f"{name}/{pace}: {error}")
                admitted.append(None)
                output.append((name, pace, mode, ladder[0], "-", "NOT_CERTIFIED",
                               "-", "-", "-", "-", foot_cap, "-", rate_cap))
        speeds[name] = tuple(admitted)
    with (root / "a5-speed-scorecard.tsv").open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(("species", "pace", "profile", "target_bl_s", "admitted_bl_s",
                         "target_status", "measured_peak_bl_s", "cycle_bl", "frequency_hz",
                         "peak_foot_u_s", "foot_limit_u_s", "peak_segment_deg_s", "segment_limit_deg_s"))
        writer.writerows(output)
    for error in failures:
        print(error)
    return speeds


def target_check(root):
    rows = read_rows(root / "a5-speed-scorecard.tsv")
    required = {(name, pace) for name in SPECIES for pace in PACES}
    ok = (
        len(rows) == 9
        and {(r["species"], r["pace"]) for r in rows} == required
        and all(
            r["target_status"] == "TARGET_PASS"
            and near(float(r["target_bl_s"]), SPEED_LADDERS[r["species"]][PACES.index(r["pace"])][0])
            and near(float(r["admitted_bl_s"]), float(r["target_bl_s"]))
            for r in rows
        )
    )
    for row in rows:
        if row["target_status"] != "TARGET_PASS":
            print(f"{row['species']}/{row['pace']}: {row['admitted_bl_s']} / {row['target_bl_s']} BL/s")
    return ok

def check(root):
    expected_speeds = {
        "phidippus_regius": (0.09, 0.27, 0.90),
        "trochosa_ruricola": (0.09, 0.27, 1.22),
        "latrodectus_occidentalis": (0.06, 0.18, 0.45),
    }
    errors = []
    results = []
    metadata = key_values(root / "metadata.txt")
    if "ARANHAPET_H4_A5_SPEED_PROFILE" in metadata:
        try:
            expected_speeds = speed_study(root)
        except (OSError, ValueError, KeyError, IndexError) as error:
            print(f"speed study: {error}")
            return False
    for name in SPECIES:
        base = root / name
        try:
            rows = read_rows(base / "a5-points.tsv")
        except (OSError, ValueError) as e:
            errors.append(f"{name}: {e}")
            continue
        if len(rows) != 3 or sorted(r.get("pace") for r in rows) != sorted(PACES):
            errors.append(f"{name}: missing, duplicate or unexpected pace")
            continue
        for pace, speed in zip(PACES, expected_speeds[name], strict=True):
            row = next(r for r in rows if r["pace"] == pace)
            directory = base / "stride-calibration" / pace
            status = row["status"]
            try:
                if speed is None:
                    raise ValueError("speed study has no valid certificate")
                actual = float(row["requested_bl_s"])
                if not math.isfinite(actual) or abs(actual - speed) > 1e-6:
                    raise ValueError("requested pace changed")
                if status not in ADMITTED:
                    raise ValueError(f"not admitted: {status}")
                if int(row["min_complete_cycles"]) < 5:
                    raise ValueError("fewer than five complete cycles per leg")
                reach = float(row["min_preview_reach_u"])
                if not math.isfinite(reach) or reach < 8.0:
                    raise ValueError("missing or insufficient preview reach")
                selected = row["selected"]
                if selected not in {"reference", "reference-short"} and not (
                    selected.startswith("candidate-") and selected[10:].isdigit()
                ):
                    raise ValueError("unexpected selected candidate identifier")
                if (directory / "selected.txt").read_text().strip() != selected:
                    raise ValueError("selected identifier differs")
                case = directory / selected
                if digest(directory / "selected.ron") != digest(case / "certified.ron"):
                    raise ValueError("selected preset differs from certificate")
                if digest(directory / "walk.tsv") != digest(case / "walk.tsv"):
                    raise ValueError("selected replay differs from certificate")
                if not trace_pass(case / "walk.tsv"):
                    raise ValueError("selected spatial trace is not PASS")
                score = float(row["selected_score"])
                if not math.isfinite(score):
                    raise ValueError("nonfinite selected score")
                if status == "IMPROVED":
                    reference_score = float(row["baseline_score"])
                    if not math.isfinite(reference_score) or not score + 1e-6 < reference_score:
                        raise ValueError("claimed improvement not supported")
                results.append((name, pace, status, selected, actual))
            except (OSError, ValueError, KeyError) as e:
                errors.append(f"{name}/{pace}: {e}")
        if not (base / "a5-selected.ron").is_file():
            errors.append(f"{name}: selected library missing")
    with (root / "a5-scorecard.tsv").open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(("species", "pace", "status", "selected", "speed_bl_s"))
        writer.writerows(results)
    print(f"certified_points={len(results)}/9")
    print(f"improved_points={sum(r[2] == 'IMPROVED' for r in results)}")
    print(f"reference_retained={sum(r[2] == 'REFERENCE_RETAINED' for r in results)}")
    for error in errors:
        print(error)
    return len(results) == 9 and not errors


def reuse_approved(root, previous):
    """Reuse only previous, byte-identical traces with unchanged physics.

    The runner verifies SHA256SUMS before invoking this function. Reused
    species retain their original metadata and certificates. The combined
    --check still independently validates every selected trace.
    """
    allowed = {
        "crates/spider-bridge/examples/ground_envelope/a5_search.rs",
        "tools/h4_a5_report.py",
        "tools/run_stage24_h4_a5_checks.sh",
    }

    def patch_blocks(path):
        text = path.read_text()
        blocks = {}
        for block in re.split(r"(?=^diff --git )", text, flags=re.M):
            if not block.strip():
                continue
            match = re.match(r"diff --git a/(\S+) b/(\S+)\n", block)
            if not match or match[1] != match[2] or match[2] in blocks:
                raise ValueError("unexpected source diff layout; run the complete study")
            if match[2] not in allowed:
                blocks[match[2]] = block
        return blocks

    old_metadata = (previous / "metadata.txt").read_text()
    current_metadata = (root / "metadata.txt").read_text()
    if old_metadata.splitlines()[0] != current_metadata.splitlines()[0]:
        raise ValueError("different Git HEAD; run the complete study")
    old = key_values(previous / "metadata.txt")
    current = key_values(root / "metadata.txt")
    for key in ("ARANHAPET_H4_A5_SPEED_PROFILE", "ARANHAPET_H4_BRAKE_TICKS",
                "ARANHAPET_H4_A02", "ARANHAPET_H4_A2B", "ARANHAPET_H4_A4"):
        if key not in old or old[key] != current.get(key):
            raise ValueError(f"incompatible previous experiment: {key}")
    if patch_blocks(previous / "local-changes.patch") != patch_blocks(root / "local-changes.patch"):
        raise ValueError("physical/source diff changed; run the complete study")
    for name in (SPECIES[0], SPECIES[2]):
        base = previous / name
        points = read_rows(base / "a5-points.tsv")
        if len(points) != 3 or {r["pace"] for r in points} != set(PACES):
            raise ValueError(f"{name}: incomplete reused points")
        for pace, ladder in zip(PACES, SPEED_LADDERS[name], strict=True):
            row = next(r for r in points if r["pace"] == pace)
            if row["status"] not in ADMITTED or not near(float(row["requested_bl_s"]), ladder[0]):
                raise ValueError(f"{name}/{pace}: previous target was not admitted")
            directory = base / "stride-calibration" / pace
            selected = directory / row["selected"]
            if (digest(directory / "selected.ron") != digest(selected / "certified.ron")
                    or digest(directory / "walk.tsv") != digest(selected / "walk.tsv")
                    or not trace_pass(selected / "walk.tsv")):
                raise ValueError(f"{name}/{pace}: invalid reused certificate")
        shutil.copytree(base, root / name, dirs_exist_ok=True)
    provenance = root / "reused-evidence"
    provenance.mkdir(exist_ok=True)
    for name in ("metadata.txt", "local-changes.patch", "SHA256SUMS", "status.txt"):
        shutil.copy2(previous / name, provenance / name)
    (root / "reused-species.txt").write_text(
        f"source={previous}\nspecies={SPECIES[0]},{SPECIES[2]}\n"
        f"source_metadata_sha256={digest(previous / 'metadata.txt')}\n"
        f"source_manifest_sha256={digest(previous / 'SHA256SUMS')}\n"
        "reuse=previous_sampled_evidence_not_new_execution\n"
    )
    return True


def visual(root):
    # Use the existing actual replay generator for both accepted and
    # rejected candidates. Workspace plots are made for selected aliases
    # only, because a rejected trace can contain no moving frames.
    from h24_replay import render_replay
    from h32b_workspace import measure

    errors = []
    rows = []
    esc = html.escape
    for name in SPECIES:
        base = root / name
        try:
            points = {r["pace"]: r for r in read_rows(base / "a5-points.tsv")}
        except (OSError, ValueError) as e:
            errors.append(f"{name}: {e}")
            continue
        for pace in PACES:
            directory = base / "stride-calibration" / pace
            row = points.get(pace, {})
            links = []
            if (directory / "walk.tsv").exists():
                try:
                    measure(directory)
                    render_replay(directory, errors, back="../../../index.html")
                    links.append(
                        f'<a href="{directory.relative_to(root)}/replay.html">Selecionado</a>'
                    )
                except (OSError, ValueError, IndexError) as e:
                    errors.append(f"{name}/{pace} selected: {e}")
            for case in sorted(p for p in directory.glob("*") if p.is_dir()):
                if not (case / "walk.tsv").exists():
                    continue
                try:
                    _, data = render_replay(case, errors, back="../../../../index.html")
                    status = data["scenarios"]["walk"]["status"]
                    links.append(
                        f'<a href="{case.relative_to(root)}/replay.html">'
                        f'{esc(case.name)} ({esc(status)})</a>'
                    )
                except (OSError, ValueError, IndexError) as e:
                    errors.append(f"{case}: {e}")
            status = row.get("status", "MISSING")
            cells = [
                name, pace, row.get("requested_bl_s", "-"), status,
                row.get("baseline_score", "-"), row.get("selected_score", "-"),
                row.get("cycle_bl", "-"), row.get("all_stance_fraction", "-"),
                row.get("mean_joint_closure_bl", "-"),
            ]
            rows.append("<tr>" + "".join(f"<td>{esc(c)}</td>" for c in cells)
                        + "<td>" + "<br>".join(links) + "</td></tr>")
    headings = (
        "Espécie", "Pace", "BL/s", "Resultado", "Score A4", "Score A5",
        "Ciclo (BL)", "Oito apoios", "Fechamento médio (BL)", "Replays",
    )
    page = """<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<title>AranhaPet — A5</title><style>
body{background:#10161e;color:#e8eef5;font:15px system-ui;margin:30px}
a{color:#91c9ff}table{border-collapse:collapse}td,th{padding:8px;
border-bottom:1px solid #40505c;text-align:left;vertical-align:top}
</style><h1>H4 A5 — busca offline de ciclos</h1>
<p>Todos os replays são evidência da execução real. Uma alternativa rejeitada não é um preset certificado.
REFERENCE_RETAINED significa que nenhuma alternativa auditada superou a referência.</p>
<p><a href="a5-scorecard.tsv">Scorecard</a> · <a href="dynamic.log">Log</a></p>
<table><tr>"""
    page += "".join(f"<th>{h}</th>" for h in headings) + "</tr>"
    page += "".join(rows) + "</table>"
    if (root / "a5-speed-scorecard.tsv").is_file():
        page += '<p><a href="a5-speed-scorecard.tsv">Velocidades, frequência e picos cinemáticos</a></p>'
    for name in SPECIES:
        base = root / name
        attempt_table = base / "a5-speed-attempts.tsv"
        if not attempt_table.is_file():
            continue
        page += f"<h2>{esc(name)} — tentativas de velocidade</h2>"
        page += f'<p><a href="{attempt_table.relative_to(root)}">Tabela de tentativas</a></p>'
        for attempt in read_rows(attempt_table):
            if attempt["status"] != "REJECTED" or attempt["path"].startswith("stride-calibration/"):
                continue
            directory = base / attempt["path"]
            for case in sorted(p for p in directory.glob("*") if p.is_dir()):
                if (case / "walk.tsv").is_file():
                    render_replay(case, errors, back="../../../../../index.html")
                    page += (
                        f'<p><a href="{case.relative_to(root)}/replay.html">'
                        f'{esc(attempt["pace"])} {esc(attempt["attempt_bl_s"])} BL/s — {esc(case.name)}</a></p>'
                    )
    page += "</html>"
    (root / "index.html").write_text(page, encoding="utf-8")
    for error in errors:
        print(error)
    return bool(rows) and not errors


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--visual", action="store_true")
    mode.add_argument("--targets", action="store_true")
    mode.add_argument("--reuse-approved", type=Path)
    args = parser.parse_args()
    if args.reuse_approved is not None:
        result = reuse_approved(args.root, args.reuse_approved)
    else:
        result = check(args.root) if args.check else (
            target_check(args.root) if args.targets else visual(args.root)
        )
    raise SystemExit(0 if result else 1)
