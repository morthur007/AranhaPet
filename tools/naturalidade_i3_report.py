#!/usr/bin/env python3
"""Report independent seeds without treating a scripted feeding as success."""
import csv
import sys
from pathlib import Path

root = Path(sys.argv[1])
names = ["seed45", "seed913", "seed2731", "scarcity", "resume", "uninterrupted"]
records = {}
for name in names:
    with (root / name / "survival.tsv").open() as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    last = {r["species"]: r for r in rows}
    if len(last) != 2:
        raise SystemExit(f"{name}: expected two active hunters")
    records[name] = last

def n(r, field):
    return int(r[field])

with (root / "summary.tsv").open("w") as f:
    fields = ["scenario", "species", "seconds", "health", "hunger", "hydration", "meals",
              "distance_mm", "death", "population", "spawned", "captures", "escapes",
              "consumed", "carcasses", "attempts", "drinks", "phase"]
    out = csv.DictWriter(f, fieldnames=fields, delimiter="\t", extrasaction="ignore")
    out.writeheader()
    for name, group in records.items():
        for r in group.values():
            out.writerow({"scenario": name, **r})

for name, group in records.items():
    a, b = group.values()
    if n(a, "consumed") != n(a, "meals") + n(b, "meals"):
        raise SystemExit(f"{name}: meals do not equal population consumption")
    if n(a, "spawned") != n(a, "population") + n(a, "consumed") + n(a, "carcasses"):
        raise SystemExit(f"{name}: population conservation failure")
for species in records["seed45"]:
    if sum(n(records[name][species], "meals") for name in names[:3]) < 1:
        raise SystemExit(f"{species}: no spontaneous feeding in three seeds")
    if not all(float(records[name][species]["distance_mm"]) > 1 for name in names[:3]):
        raise SystemExit(f"{species}: insufficient autonomous motion")
    r = records["scarcity"][species]
    if n(r, "meals") != 0 or n(r, "spawned") != 0 or r["death"] == "None":
        raise SystemExit(f"{species}: scarcity negative control failed")
if (root / "resume/fingerprint.txt").read_text() != (root / "uninterrupted/fingerprint.txt").read_text():
    raise SystemExit("checkpoint trajectory divergence")
print("Shared world gates PASS")
