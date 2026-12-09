"""Aggregate complete A2.2 trials. A blank cell means no valid measurement."""
import csv
import sys
from collections import defaultdict

groups = defaultdict(dict)
with open(sys.argv[1], encoding="utf8") as source:
    for row in csv.DictReader(source):
        key = int(row["accel_u_s2"]), float(row["omega_rad_s"]), row["entry"]
        group = groups[float(row["speed_u_s"])]
        if key in group:
            raise ValueError(f"duplicate trial {key}")
        group[key] = row

writer = csv.writer(sys.stdout)
writer.writerow("speed,safe_omega,brake_distance_u,accel_time_s,accel_safe,passed_180,passed_360,passed_720,foot_speed_gt_85,radius_gt_99,swing_floor_100".split(","))
for speed, group in sorted(groups.items()):
    def trials(accel, omega):
        return [group[accel, omega, entry] for entry in ("Rest", "Moving", "AfterBrake")]

    def limit(sign):
        safe = None
        for rate in (0, .04, .08, .12, .20, .30):
            if any(r["status"] != "PASS" for r in trials(180, sign * rate)):
                break
            safe = rate
        return safe

    counts = []
    for accel in (180, 360, 720):
        required = [r for w in (0, -.04, .04, -.08, .08) for r in trials(accel, w)]
        counts.append(sum(r["status"] == "PASS" for r in required))
        if accel == 180:
            production = required
    accel_safe = ""
    for accel, passed in zip((180, 360, 720), counts):
        if passed != 15:
            break
        accel_safe = accel
    straight = group[180, 0, "Rest"]
    rates = (limit(-1), limit(1))
    writer.writerow([speed, min(rates) if None not in rates else "",
                     straight["brake_distance_u"], straight["accel_time_s"], accel_safe, *counts,
                     any(float(r["max_foot_speed_ratio"]) > .85 for r in production),
                     any(float(r["max_foot_radius_ratio"]) > .99 for r in production),
                     any(float(r["swing_at_floor_fraction"] or 0) == 1 for r in production)])
