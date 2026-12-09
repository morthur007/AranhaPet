#!/usr/bin/env python3
"""Strict trace completeness check and action fractions for scripted probes."""
import csv
import math
import sys
from collections import Counter
from pathlib import Path

ACTIONS = ('Rest', 'Explore', 'Observe', 'Hunt', 'Flee', 'Freeze', 'Investigate', 'Groom')
CASES = {'landed_fly': 1800, 'fast_cursor': 600, 'slow_cursor': 600, 'quiet': 600}
TEMPERAMENTS = ('generic', 'bold', 'shy')
DRIVES = ('hunger', 'energy', 'fear', 'curiosity', 'boredom', 'alertness', 'shelter_need')
COLORS = dict(zip(ACTIONS, ('#94a3b8', '#0d9488', '#2563eb', '#7c3aed', '#dc2626', '#ea580c', '#0891b2', '#a3a3a3')))

def read(root, temperament, case, ticks):
    path = root / f'{temperament}-{case}.csv'
    with path.open() as stream:
        rows = list(csv.DictReader(stream))
    if len(rows) != ticks or any(int(r['tick']) != i for i, r in enumerate(rows)):
        raise ValueError(f'incomplete trace: {path}')
    for r in rows:
        if r['action'] not in ACTIONS or not all(0 <= float(r[k]) <= 1 for k in DRIVES):
            raise ValueError(f'invalid action or drive: {path} tick {r["tick"]}')
        if not math.isfinite(float(r['clearance'])) or float(r['clearance']) < 8:
            raise ValueError(f'clearance: {path} tick {r["tick"]}')
        if not all(math.isfinite(float(r[k])) for k in ('body_x','body_y','speed','heading')):
            raise ValueError(f'nonfinite pose: {path} tick {r["tick"]}')
    first = rows[0]['action']
    if case == 'landed_fly' and (first != 'Hunt' or not any(r['capture'] == 'true' for r in rows)):
        raise ValueError(f'capture scenario failed: {path}')
    if case == 'fast_cursor' and first not in ('Flee','Freeze'):
        raise ValueError(f'reflex scenario failed: {path}')
    if case == 'slow_cursor' and first not in ('Observe','Investigate'):
        raise ValueError(f'observation scenario failed: {path}')
    if case == 'quiet' and first != 'Rest':
        raise ValueError(f'rest scenario failed: {path}')
    return rows

def main(root):
    traces = [(t,c,read(root,t,c,n)) for t in TEMPERAMENTS for c,n in CASES.items()]
    with (root/'etogram.csv').open('w',newline='') as stream:
        writer=csv.writer(stream)
        writer.writerow(('temperament','case','ticks',*ACTIONS))
        for t,c,rows in traces:
            counts=Counter(r['action'] for r in rows)
            writer.writerow((t,c,len(rows),*(counts[a]/len(rows) for a in ACTIONS)))
    # Fixed timeline geometry in SVG display coordinates only, no simulation effect.
    svg=['<svg xmlns="http://www.w3.org/2000/svg" width="1100" height="510" viewBox="0 0 1100 510">', '<rect width="1100" height="510" fill="white"/>', '<g font-family="sans-serif" font-size="13" fill="#1e293b">', '<text x="20" y="24" font-size="19">Scripted behavioural probes — action timeline</text>']
    for index,(t,c,rows) in enumerate(traces):
        y=46+index*32
        svg.append(f'<text x="20" y="{y+13}">{t} · {c}</text>')
        start=0
        for i in range(1,len(rows)+1):
            if i==len(rows) or rows[i]['action']!=rows[start]['action']:
                a=rows[start]['action'];x=220+850*start/len(rows);w=850*(i-start)/len(rows)
                svg.append(f'<rect x="{x:.3f}" y="{y}" width="{w:.3f}" height="20" fill="{COLORS[a]}"/>')
                start=i
    for i,a in enumerate(ACTIONS):
        x=20+i*134
        svg.append(f'<rect x="{x}" y="450" width="13" height="13" fill="{COLORS[a]}"/><text x="{x+18}" y="461">{a}</text>')
    svg.append('<text x="20" y="489">Each row is normalized to its own duration; these are not free-running activity budgets.</text></g></svg>')
    (root/'etogram.svg').write_text('\n'.join(svg))
    print(f'PASS {len(traces)} scripted traces, {sum(len(r) for _,_,r in traces)} ticks')

if __name__=='__main__':
    main(Path(sys.argv[1]))
