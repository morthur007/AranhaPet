#!/usr/bin/env python3
"""Independent A6 R3 acceptance and replay index; never synthesize poses."""
import argparse
import csv
import hashlib
import html
import math
from pathlib import Path

from h24_replay import render_replay
from h4_a5_report import key_values

PACES = ("creep", "walk", "run")
TARGETS = {
    "phidippus_regius": (120, 4, 4, (0.09, 0.54, 3.4)),
    "trochosa_ruricola": (240, 10, 3, (0.09, 0.75, 13.8)),
    "latrodectus_occidentalis": (120, 4, 4, (0.06, 0.36, 5.22)),
}
LEGS = {f"{side}{i}" for side in "LR" for i in range(1, 5)}
GROUP_A = {"L1", "R2", "L3", "R4"}
GROUP_B = LEGS - GROUP_A


def check_contacts(frame):
    require(set(frame) == LEGS, "incomplete actual frame")
    airborne = {name for name, (_, _, stance) in frame.items() if not stance}
    require(len(airborne) <= 4 and (airborne <= GROUP_A or airborne <= GROUP_B), "overlap between support groups")


def rows(path):
    with path.open(newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def near(a, b, tol=1e-6):
    return math.isfinite(a) and abs(a - b) <= tol


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def angle(a, b):
    cross = (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
    return math.degrees(math.atan2(math.hypot(*cross), sum(x*y for x, y in zip(a, b, strict=True))))


def trace_gate(path, hz, foot_cap, segment_cap, accel, decel, speed_cap):
    """Stream all F/L records and verify physical margins, continuity and rates."""
    previous, current = {}, {}
    ticks = -1
    status = None
    velocity = 0.0
    peak = peak_foot = peak_segment = 0.0
    reach = gap = math.inf
    velocities = []
    counts = dict.fromkeys(sorted(LEGS), 0)
    contact_counts = []
    for line in path.open():
        p = line.rstrip("\n").split("\t")
        if p[0] == "F":
            require(status is None, "frame after final status")
            if ticks >= 0:
                check_contacts(current)
                contact_counts.append(tuple(counts.values()))
                previous = current
            current = {}
            require(int(p[1]) == ticks + 1 and p[2] == "ok", "invalid actual frame/clock")
            ticks += 1
            v = float(p[7])
            require(math.isfinite(v) and -1e-7 <= v <= speed_cap + 1e-6, "body speed outside profile")
            require(v - velocity <= accel/hz + 1e-6 and velocity - v <= decel/hz + 1e-6, "body acceleration outside profile")
            velocity = v
            velocities.append(v)
            peak = max(peak, v)
            r, g, body, support = map(float, p[9:13])
            require(all(map(math.isfinite, (r, g, body, support))), "invalid margins")
            require(r >= 8-1e-7 and g >= 6-1e-7 and body > 0 and support > 0, "physical margin failed")
            reach, gap = min(reach, r), min(gap, g)
        elif p[0] == "L":
            require(ticks >= 0 and status is None and len(p) == 34 and p[3] == "1", "invalid anatomical leg")
            name = p[1]
            require(name in LEGS and name not in current and p[2] in ("0", "1"), "invalid leg identity/contact")
            xyz = tuple(map(float, p[10:34]))
            foot = tuple(map(float, p[4:7]))
            require(all(map(math.isfinite, xyz + foot)), "nonfinite geometry")
            joints = tuple(xyz[i:i+3] for i in range(0, 24, 3))
            stance = p[2] == "1"
            require(not stance or abs(foot[2]) <= 1e-7, "stance foot off floor")
            current[name] = (foot, joints, stance)
            if previous:
                old, oldj, oldstance = previous[name]
                counts[name] += int(stance != oldstance)
                distance = math.dist(foot, old)
                require(not (stance and oldstance) or distance <= 1e-7, "stance anchor slid")
                peak_foot = max(peak_foot, hz * distance)
                for j in range(7):
                    a = tuple(oldj[j+1][k]-oldj[j][k] for k in range(3))
                    b = tuple(joints[j+1][k]-joints[j][k] for k in range(3))
                    peak_segment = max(peak_segment, hz * angle(a, b))
        elif p[0] == "S":
            require(status is None, "duplicate final status")
            status = p[1]
    require(ticks > 0 and status == "PASS" and near(velocity, 0), "trace did not settle successfully")
    check_contacts(current)
    require(all(stance for _, _, stance in current.values()), "final pose not in stance")
    require(peak_foot <= foot_cap + 1e-5 and peak_segment <= segment_cap + 1e-5, "measured rates exceeded profile")
    contact_counts.append(tuple(counts.values()))
    return {"frames": ticks+1, "peak": peak, "reach": reach, "gap": gap, "foot": peak_foot, "segment": peak_segment, "velocities": velocities, "contact_counts": contact_counts}


def verify_restarts(directory, transitions, governor, trace, hz, speeds):
    """Check actual restart intervals, not merely the STOP_RESTART summary."""
    proofs = rows(directory / "a6-restart-proofs.tsv")
    restarts = [r for r in transitions if r["kind"] == "STOP_RESTART"]
    require(len(proofs) == len(restarts) == 3, "missing restart proofs")
    require([p["pace"] for p in proofs] == [r["from"] for r in restarts], "restart proof identity/order")
    for p, r in zip(proofs, restarts, strict=True):
        pace = p["pace"]
        stopped = int(r["end_tick"])
        start, steady, end = (int(p[k]) for k in ("start_tick", "steady_start_tick", "end_tick"))
        target = speeds[PACES.index(pace)] * 164
        require(start == stopped + 12*hz//60 and start < steady < end < trace["frames"], "invalid restart interval")
        index = transitions.index(r)
        require(index+1 < len(transitions) and end <= int(transitions[index+1]["start_tick"]), "restart proof overlaps next edge")
        require(p["group"] in ("nominal", "A", "B") and 0 <= float(p["slot_fraction"]) <= 1, "invalid restart policy")
        steps = int(p["ramp_steps"])
        require(steps in (1, 2, 4) and near(float(p["target_u_s"]), target), "invalid restart ramp")
        require(all(near(v, 0) for v in trace["velocities"][stopped:start+1]), "rest moved before restart")
        require(trace["contact_counts"][stopped] == trace["contact_counts"][start], "contact changed during rest hold")
        commands = []
        for row in governor[start:end]:
            request = float(row["requested_u_s"])
            require(row["reason"] == "RESTART" and near(float(row["command_u_s"]), request) and float(row["actual_u_s"]) > 0, "restart relied on derating or Stop")
            if not commands or not near(commands[-1], request):
                commands.append(request)
        fractions = {1: [1.0], 2: [.25, 1.0], 4: [.25, .5, .75, 1.0]}[steps]
        require(len(commands) == len(fractions) and all(near(a, target*b) for a,b in zip(commands, fractions, strict=True)), "restart command sequence differs")
        require(all(near(v, target) for v in trace["velocities"][steady:end+1]), "restart did not sustain target speed")
        require(end-steady+1 >= 126*hz//60, "restart steady interval too short")
        require(all(b-a >= 4 for a,b in zip(trace["contact_counts"][steady], trace["contact_counts"][end], strict=True)), "restart did not renew all contacts")


def check(root, name):
    hz, factor, swing_ticks, speeds = TARGETS[name]
    species = root / name
    profile = key_values(species / "a6-profile.txt")
    run_speed = speeds[2] * 164
    accel, decel = run_speed / .2, run_speed * hz / 5
    for key, expected in {"schema": 3, "hz": hz, "dt_s": 1/hz, "body_length_u": 164,
                          "rate_factor": factor, "swing_min_s": swing_ticks/hz,
                          "max_foot_speed_u_s": factor*900, "max_segment_rate_deg_s": factor*720,
                          "accel_u_s2": accel, "decel_u_s2": decel, "run_speed_u_s": run_speed}.items():
        require(near(float(profile[key]), expected), f"profile mismatch: {key}")
    provenance = Path(__file__).resolve().parents[1] / "species/gaits/a6-r3/PROVENANCE.tsv"
    original = next(r for r in rows(provenance) if r["species"] == name)
    require(int(original["hz"]) == hz, "wrong frozen clock")
    require(digest(species / "a5-r3-run.ron") == original["certificate_sha256"], "frozen Run changed")
    endpoint_metrics = []
    for pace, speed in zip(PACES, speeds, strict=True):
        directory = species / "endpoints" / pace
        require((directory / "certified.ron").is_file(), f"missing {pace} certificate")
        t = trace_gate(directory / "walk.tsv", hz, factor*900, factor*720, accel, decel, speed*164)
        require(near(t["peak"], speed*164), f"{pace} target not reached")
        endpoint_metrics.append(t)
    same_trace = digest(species / "endpoints/run/walk.tsv") == original["trace_sha256"]
    require(same_trace, "frozen Run trace changed")
    library = rows(species / "a6-library.tsv")
    require([r["pace"] for r in library] == list(PACES), "wrong library identities/order")
    for r, speed in zip(library, speeds, strict=True):
        require(r["status"] == "PASS" and near(float(r["speed_bl_s"]), speed) and near(float(r["decel_u_s2"]), decel), "library endpoint changed")
    require(library[-1]["candidate"] == original["candidate"], "wrong Run candidate")
    directory = species / "stride-calibration/a6-transitions"
    summary = key_values(species / "a6-summary.txt")
    require(summary.get("status") == "PASS", summary.get("reason", "dynamic failed"))
    t = trace_gate(directory / "walk.tsv", hz, factor*900, factor*720, accel, decel, run_speed)
    require(near(t["peak"], run_speed), "live Run target never attained")
    transitions = rows(directory / "a6-transitions.tsv")
    expected = {("TRANSITION", a, b) for a in PACES for b in PACES if a != b}
    expected |= {("STOP_RESTART", a, a) for a in PACES}
    expected.add(("FINAL_STOP", "creep", "stop"))
    keys = [(r["kind"], r["from"], r["to"]) for r in transitions]
    require(len(keys) == len(set(keys)) == len(expected) and set(keys) == expected, "missing/duplicate transition")
    previous_end = 0
    for r in transitions:
        start, end = int(r["start_tick"]), int(r["end_tick"])
        require(previous_end <= start < end < t["frames"] and r["status"] == "PASS", "invalid edge interval")
        previous_end = end
        target = 0 if r["to"] == "stop" else speeds[PACES.index(r["to"])] * 164
        require(near(float(r["target_u_s"]), target) and near(float(r["end_speed_u_s"]), target), "derated edge endpoint")
        require(0 <= int(r["max_zero_gap"]) <= 3*hz//60, "involuntary stall")
        if r["kind"] == "TRANSITION":
            require(int(r["accepted_blends"]) == 4 and int(r["attempts"]) >= 4, "incomplete live blend")
            require(near(t["velocities"][end], target), "live endpoint speed differs from report")
        else:
            braking = int(r["braking_ticks"])
            require(1 <= braking <= 6 and near(t["velocities"][start+braking], 0), "Stop brake duration differs")
            require(near(t["velocities"][end], 0), "Stop did not settle")
    governor = rows(directory / "governor.tsv")
    require(len(governor) == t["frames"]-1, "missing live governor records")
    for i, r in enumerate(governor, 1):
        require(int(r["tick"]) == i and near(float(r["actual_u_s"]), t["velocities"][i]), "governor/trace mismatch")
        if float(r["actual_u_s"]) > 1e-7:
            require(int(r["stop_preview_ticks"]) > 0, "moving without Stop proof")
    verify_restarts(directory, transitions, governor, t, hz, speeds)
    proofs = rows(directory / "a6-stage-proofs.tsv")
    require(len(proofs) == 24, "missing committed stage proofs")
    cursor = 0
    for edge in transitions:
        if edge["kind"] != "TRANSITION":
            continue
        previous_stage_end = int(edge["start_tick"])
        source = speeds[PACES.index(edge["from"])] * 164
        destination = speeds[PACES.index(edge["to"])] * 164
        for stage in range(1, 5):
            proof = proofs[cursor]
            cursor += 1
            start, end = int(proof["start_tick"]), int(proof["end_tick"])
            require(previous_stage_end <= start < end <= int(edge["end_tick"]), "stage range outside edge")
            previous_stage_end = end
            request = source + (destination-source)*stage/4
            require(near(float(proof["alpha"]), 1/(5-stage)) and near(float(proof["target_u_s"]), request), "wrong stage target")
            require(0 <= float(proof["slot_fraction"]) <= 1, "invalid stage slot")
            require(proof["hold"] in ("Immediate", "OldSwing", "RenewContacts"), "invalid stage hold policy")
            require(governor[start]["reason"] == "BLEND", "missing actual blend event")
            require(all(r["reason"] not in ("STATE_LIMIT", "RESERVE_STOP") and float(r["actual_u_s"]) > 0 for r in governor[start:end]), "stage relied on forced slowdown")
            steady_start = int(proof["steady_start_tick"])
            require(start < steady_start < end, "invalid steady interval")
            require(all(b-a >= 4 for a,b in zip(t["contact_counts"][steady_start], t["contact_counts"][end], strict=True)), "stage did not renew every contact at target speed")
            stable = 6*hz//60
            require(end-steady_start+1 >= stable and all(near(v, request) for v in t["velocities"][steady_start:end+1]), "stage did not settle at exact speed")
        require(previous_stage_end == int(edge["end_tick"]), "edge ended outside final proof")
    return (name, "PASS", hz, 3, 6, 3, t["frames"], t["peak"]/164, t["reach"], t["gap"], t["foot"], t["segment"], "YES" if same_trace else "NO", "")


def main(root, names):
    results, links, visual_errors = [], [], []
    for name in names:
        hz = TARGETS[name][0]
        species = root / name
        try:
            result = check(root, name)
        except (OSError, ValueError, KeyError, IndexError, StopIteration) as exc:
            reason = str(exc)
            summary_path = species / "a6-summary.txt"
            if summary_path.is_file():
                summary = key_values(summary_path)
                dynamic = summary.get("reason", "")
                if summary.get("status") == "FAIL" and dynamic and dynamic != reason:
                    reason = f"{dynamic} | report: {reason}"
            result = (name, "FAIL", hz, "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", reason)
        results.append(result)
        print("\t".join(map(str, result)))
        # Render every available endpoint/transition and rejected seed, even on failure.
        for path in sorted(species.rglob("walk.tsv")):
            directory = path.parent
            if directory == species:
                continue
            try:
                back = "../" * len(directory.relative_to(root).parts) + "index.html"
                render_replay(directory, visual_errors, back=back, hz=hz)
                link = (directory / "replay.html").relative_to(root).as_posix()
                links.append(f'<li><a href="{html.escape(link)}">{html.escape(directory.relative_to(root).as_posix())}</a></li>')
            except (OSError, ValueError, KeyError, IndexError) as exc:
                visual_errors.append(f"{directory}: {exc}")
    header = ("species", "status", "hz", "points", "edges", "restarts", "frames", "peak_bl_s", "min_reach_u", "min_gap_u", "peak_foot_u_s", "peak_segment_deg_s", "run_trace_identical", "reason")
    with (root / "a6-scorecard.tsv").open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(header)
        writer.writerows(results)
    table = "<table><thead><tr>"+"".join(f"<th>{html.escape(x)}</th>" for x in header)+"</tr></thead><tbody>"
    table += "".join("<tr>"+"".join(f"<td>{html.escape(str(x))}</td>" for x in r)+"</tr>" for r in results)+"</tbody></table>"
    (root / "index.html").write_text('<!doctype html><meta charset="utf-8"><title>A6 R3</title><style>body{font:15px system-ui;margin:24px}table{border-collapse:collapse}td,th{padding:6px;border:1px solid #bbb}li{margin:5px}</style><h1>A6 R3 — integração de marchas</h1><p>Replays reais no relógio de cada espécie. PASS exige endpoints, transições e Stop/restart.</p><a href="a6-scorecard.tsv">Scorecard TSV</a>'+table+'<h2>Replays</h2><ul>'+"".join(links)+'</ul><pre>'+html.escape("\n".join(map(str, visual_errors)))+'</pre>', encoding="utf-8")
    return all(r[1] == "PASS" for r in results) and not visual_errors


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("species", choices=tuple(TARGETS)+("all",), default="all", nargs="?")
    args = parser.parse_args()
    raise SystemExit(0 if main(args.root, tuple(TARGETS) if args.species == "all" else (args.species,)) else 1)
