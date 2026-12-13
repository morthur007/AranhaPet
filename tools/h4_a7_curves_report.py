#!/usr/bin/env python3
"""Independent A7.1 admission report; reuses the real sampled A6 trace gate."""
import argparse
import csv
import html
import math
import os
from pathlib import Path

from h4_a6_r3_report import TARGETS, PACES, digest, near, require, rows, trace_gate
from h4_a5_report import key_values
from h24_replay import render_replay


def expected_cases():
    return {f'{pace}-{suffix}': pace for pace in PACES for suffix in (
        'straight', 'cw-low-stop', 'cw-high-stop', 'cw-low-exit',
        'ccw-low-stop', 'ccw-high-stop', 'ccw-low-exit')}


def body_frames(path):
    frames = []
    for line in path.open():
        p = line.rstrip('\n').split('\t')
        if p[0] == 'F':
            frames.append((int(p[1]), *map(float, p[4:9]), []))
        elif p[0] == 'L':
            frames[-1][-1].append(p[2] == '1')
    return frames


def verify_motion(directory, case, profile, speed, hz):
    result = key_values(directory / 'a7-result.txt')
    require(result['status'] == 'PASS', result['reason'])
    accel, decel = (float(profile[k]) for k in ('accel_u_s2', 'decel_u_s2'))
    trace = trace_gate(directory / 'walk.tsv', hz, float(profile['max_foot_speed_u_s']),
                       float(profile['max_segment_rate_deg_s']), accel, decel, speed)
    require(near(trace['peak'], speed), 'target speed not reached')
    frames = body_frames(directory / 'walk.tsv')
    log = rows(directory / 'a7-ticks.tsv')
    start, end, stop, finish = (int(result[k]) for k in ('arc_start','arc_end','stop_start','end_tick'))
    period = int(result['period_ticks'])
    omega = float(result['omega_rad_s'])
    require(len(frames) == len(log)+1 == finish+1 and 0 < start <= end <= stop < finish, 'bad case intervals')
    require(near(float(result['speed_u_s']), speed), 'wrong target')
    require(period > 0 and start >= 2*period, 'entry too short')
    require(not all(frames[start][-1]) and not all(frames[stop][-1]), 'entry/Stop did not occur in swing')
    straight = case.endswith('-straight')
    exit_curve = case.endswith('-exit')
    policy = key_values(directory / 'a7-curve-policy.txt')
    expected_scheduler = 'legacy-control' if straight or case.startswith('creep-') else 'distance-phase'
    require(policy['scheduler'] == expected_scheduler, 'unexpected curve scheduler')
    require(near(float(policy['lead']), float(profile['curve_lead'])), 'curve lead mismatch')
    require((result['exit'] == 'true') == exit_curve, 'incorrect exit mode')
    if straight:
        require(start == end == stop and near(omega, 0), 'straight control changed yaw')
    else:
        require(omega * (1 if '-cw-' in case else -1) > 0, 'wrong curve direction')
        require(end-start >= 3*period and abs(omega)*(end-start)/hz >= math.pi/6-1e-6, 'arc too short')
        require((end < stop) == exit_curve and (not exit_curve or stop-end >= 2*period), 'wrong exit interval')
        require(not all(frames[end][-1]), 'arc exit not asynchronous')
        # Three nominal cycles are not proof that the feet actually cycled.
        # Count real airborne -> contact transitions in the fixed rig order.
        touchdowns = [0] * 8
        for i in range(start + 1, end + 1):
            before, after = frames[i-1][-1], frames[i][-1]
            require(len(before) == len(after) == 8, 'incomplete arc contacts')
            for leg, (old, new) in enumerate(zip(before, after)):
                touchdowns[leg] += int(not old and new)
        require(min(touchdowns) >= 2, 'arc did not renew every contact twice')
    yaw = 0.0
    for i, row in enumerate(log, 1):
        tick, x, y, heading, v, w, _ = frames[i]
        _, px, py, prev_heading, old_v, _, _ = frames[i-1]
        require(tick == i == int(row['tick']), 'proof clock mismatch')
        phase = 'ENTRY' if i <= start else 'ARC' if i <= end else 'EXIT' if i <= stop else 'STOP'
        target = speed if i <= stop else 0
        target_omega = omega if phase == 'ARC' else 0
        require(row['phase'] == phase and near(float(row['requested_u_s']), target)
                and near(float(row['requested_omega']), target_omega), 'command/phase mismatch')
        require(near(v, float(row['actual_u_s'])) and near(w, float(row['actual_omega'])), 'proof/trace mismatch')
        require(near(w, target_omega), 'yaw derated')
        expected = old_v + max(-decel/hz, min(accel/hz, target-old_v))
        require(near(v, expected), 'longitudinal command not integrated exactly')
        require(near(x-px, math.cos(prev_heading)*v/hz) and near(y-py, math.sin(prev_heading)*v/hz), 'body path changed')
        require(near(math.remainder(heading-prev_heading, 2*math.pi), w/hz), 'heading integration mismatch')
        if v > 1e-8 and i <= stop:
            require(int(row['stop_preview_ticks']) > 0, 'moving without Stop proof')
        if phase == 'ARC':
            require(near(v, speed), 'arc speed derated')
            yaw += w/hz
    require(near(yaw, omega*(end-start)/hz), 'arc yaw mismatch')
    brake = next(i-stop for i in range(stop+1, finish+1) if near(frames[i][4], 0))
    require(brake == int(result['braking_ticks']) and brake <= math.ceil(speed/decel*hz)+1, 'braking gate')
    return trace, yaw, brake


def main(root, name):
    hz, factor, _, speeds = TARGETS[name]
    species = root / name
    expected = expected_cases()
    verdicts = {}
    output = []
    errors = []
    try:
        profile = key_values(species / 'a7-profile.txt')
        profile['curve_lead'] = key_values(species / 'a7-curve-profile.txt')['lead']
        require(0 <= float(profile['curve_lead']) <= 1, 'invalid curve lead')
        for key, expected_value in {'hz': hz, 'body_length_u': 164,
                                    'accel_u_s2': speeds[2]*164/.2,
                                    'decel_u_s2': speeds[2]*164*hz/5,
                                    'max_foot_speed_u_s': 900*factor,
                                    'max_segment_rate_deg_s': 720*factor}.items():
            require(near(float(profile[key]), expected_value), f'wrong profile: {key}')
        source = Path(__file__).resolve().parents[1] / 'species/gaits/a7' / f'{name}.ron'
        require(digest(source) == digest(species / 'a7-library.ron'), 'frozen library changed')
        records = rows(species / 'a7-cases.tsv')
        require(len(records) == len(expected) and {r['case']: r['pace'] for r in records} == expected, 'missing/duplicate cases')
        verdicts = {r['case']: r['status'] for r in records}
    except (OSError, ValueError, KeyError) as exc:
        errors.append(str(exc))
        profile = {}
    links = []
    for case, pace in expected.items():
        directory = species / 'curves' / case
        reason = ''
        yaw = brake = reach = gap = peak = ''
        omega = accepted = last_phase = ''
        status = 'FAIL'
        # Even a rejected proposal retains the measured accepted prefix.
        try:
            result = key_values(directory / 'a7-result.txt')
            omega = float(result['omega_rad_s'])
            accepted = int(result['end_tick'])
            proof = rows(directory / 'a7-ticks.tsv')
            last_phase = proof[-1]['phase'] if proof else 'INITIAL'
            if proof:
                peak = max(float(r['actual_u_s']) for r in proof)/164
                yaw = math.degrees(sum(float(r['actual_omega'])/hz for r in proof if r['phase'] == 'ARC'))
        except (OSError, ValueError, KeyError, IndexError):
            pass
        try:
            require(verdicts.get(case) == 'PASS', key_values(directory / 'a7-result.txt').get('reason', 'case not admitted'))
            trace, yaw_rad, brake = verify_motion(directory, case, profile, speeds[PACES.index(pace)]*164, hz)
            yaw = math.degrees(yaw_rad)
            reach, gap, peak = trace['reach'], trace['gap'], trace['peak']/164
            status = 'PASS'
        except (OSError, ValueError, KeyError, IndexError, StopIteration) as exc:
            reason = str(exc)
        output.append((case, pace, status, peak, omega, yaw, brake, reach, gap, accepted, last_phase, reason))
        if directory.is_dir():
            render_replay(directory, errors, back=os.path.relpath(root / 'index.html', directory), hz=hz)
            url = html.escape(os.path.relpath(directory / 'replay.html', root), quote=True)
            links.append(f'<li><a href="{url}">{html.escape(case)}</a> — {status}: {html.escape(reason)}</li>')
    with (root / 'a7-scorecard.tsv').open('w', newline='') as f:
        w = csv.writer(f, delimiter='\t', lineterminator='\n')
        w.writerow(('case','pace','status','peak_bl_s','requested_omega_rad_s','yaw_deg','braking_ticks','min_reach_u','min_gap_u','accepted_ticks','last_phase','reason'))
        w.writerows(output)
    count = sum(r[2] == 'PASS' for r in output)
    (root / 'index.html').write_text('<!doctype html><meta charset="utf-8"><title>A7.1</title>'
        f'<h1>{html.escape(name)} — A7.1 / {hz} Hz</h1><p>{count}/{len(expected)} casos aprovados.</p>'
        '<p><a href="a7-scorecard.tsv">Scorecard</a></p><ul>'+''.join(links)+'</ul><pre>'+html.escape('\n'.join(errors))+'</pre>')
    print(f'{name}: {count}/{len(expected)} cases PASS; {len(errors)} report errors')
    return count == len(expected) and not errors


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('species', choices=TARGETS)
    args = parser.parse_args()
    raise SystemExit(0 if main(args.root, args.species) else 1)
