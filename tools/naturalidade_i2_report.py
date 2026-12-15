#!/usr/bin/env python3
"""Summarize independent-seed trials without assuming a particular prey fate."""
import csv
import math
import sys
from pathlib import Path

out = Path(sys.argv[1])
rows = []
for name in ('seed45', 'seed913', 'seed2731', 'no-prey'):
    with (out / name / 'metrics.tsv').open() as stream:
        data = list(csv.DictReader(stream, delimiter='\t'))
    if not data:
        raise RuntimeError(f'{name}: no data')
    last = data[-1]
    for row in data:
        assert all(math.isfinite(float(v)) for k, v in row.items() if k != 'phase'), row
        assert int(row['spawned']) >= int(row['meals']), row
        assert int(row['contacts']) >= int(row['captures']) >= int(row['meals']), row
        assert float(row['wrapped']) <= float(row['silk_paid']) + 0.001, row
    rows.append({'scenario': name, **last})
with (out / 'summary.tsv').open('w') as stream:
    writer = csv.DictWriter(stream, fieldnames=list(rows[0]), delimiter='\t')
    writer.writeheader()
    writer.writerows(rows)
print((out / 'summary.tsv').read_text())
# A negative control cannot produce prey, contacts or food. Do not replace
# these ecological runs with manufactured trajectories just to make them pass.
assert all(int(rows[-1][k]) == 0 for k in ('spawned', 'contacts', 'captures', 'meals', 'released')), rows[-1]
assert all(int(r['support']) >= 3 and int(r['traps']) >= 3 for r in rows), 'incomplete construction in one or more trials'
assert any(int(r['meals']) > 0 for r in rows[:-1]), 'no autonomous feeding in the three seeds'
assert any(int(r['released']) > 0 and float(r['max_node_motion']) > 1.0 for r in rows[:-1]), 'no functional release/deformation observed'
