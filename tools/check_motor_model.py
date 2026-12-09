#!/usr/bin/env python3
"""Independent complete-grid gate for measured primitive arrival/settling times."""
import csv
import math
import sys
from pathlib import Path

PACES=('Creep','Walk','Run')
PRIMITIVES=('Straight','FaceCw','FaceCcw')

def grid(primitive):
    return [50.0*i for i in range(1,17)] if primitive=='Straight' else [15.0*i for i in range(1,12)]+[179.0]

def verify(rows):
    expected=set()
    for kind in PRIMITIVES:
        train=grid(kind)
        for pace in PACES:
            expected.update(('train',kind,pace,x) for x in train)
            expected.update(('holdout',kind,pace,(a+b)/2) for a,b in zip(train,train[1:]))
    actual={}
    failures=[]
    for r in rows:
        key=(r['partition'],r['primitive'],r['pace'],float(r['extent']))
        if key in actual or key not in expected: raise ValueError(f'duplicate or unexpected row {key}')
        a,s=int(r['arrival_ticks']),int(r['settled_ticks'])
        clearance=float(r['clearance'])
        if a<=0 or s<a or not math.isfinite(clearance) or clearance<8: raise ValueError(f'invalid measured timing {key}')
        actual[key]=r
    if actual.keys()!=expected: raise ValueError(f'incomplete calibration grid: missing={len(expected-actual.keys())}')
    max_a=max_s=0.0
    for key,r in actual.items():
        partition,kind,pace,x=key
        if partition=='train':
            if r['status']!='PASS' or any(r[k] for k in ('predicted_arrival','predicted_settled','error_arrival','error_settled','error')): raise ValueError(f'invalid calibration row {key}')
            continue
        xs=grid(kind)
        lo=max(y for y in xs if y<x); hi=min(y for y in xs if y>x)
        a=actual[('train',kind,pace,lo)];b=actual[('train',kind,pace,hi)]
        t=(x-lo)/(hi-lo)
        p=[float(a[k])+(float(b[k])-float(a[k]))*t for k in ('arrival_ticks','settled_ticks')]
        e=[abs(v/float(r[k])-1) for v,k in zip(p,('arrival_ticks','settled_ticks'))]
        reported=[float(r[k]) for k in ('predicted_arrival','predicted_settled','error_arrival','error_settled')]
        if not all(math.isfinite(v) for v in reported) or any(abs(v-w)>1e-8 for v,w in zip(reported,p+e)):
            raise ValueError(f'inconsistent model prediction {key}')
        max_a=max(max_a,e[0]);max_s=max(max_s,e[1])
        ok=max(e)<=0.05
        if r['status']!=('PASS' if ok else 'FAIL') or r['error']:raise ValueError(f'inconsistent status {key}')
        if not ok:failures.append((key,*e))
    print(f'rows={len(actual)} train=120 holdout=111 max_arrival_error={max_a:.6f} max_settled_error={max_s:.6f} failed={len(failures)}')
    for failure in failures:print('FAIL',failure)
    return failures

if __name__=='__main__':
    try:
        with Path(sys.argv[1]).open() as f: failures=verify(csv.DictReader(f))
    except (OSError,KeyError,ValueError,TypeError) as e:
        print(f'FAIL timing model: {e}');sys.exit(1)
    sys.exit(bool(failures))
