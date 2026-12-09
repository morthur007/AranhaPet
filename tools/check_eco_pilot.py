#!/usr/bin/env python3
"""Independent B3 ecology trace gate; not a substitute for the long soak."""
import csv
import math
import sys
from collections import Counter
from pathlib import Path

TEMPERAMENTS=('generic','bold','shy')
CASES={'ant_pursuit':1800,'autonomous':3600}
ACTIONS=('Rest','Explore','Observe','Hunt','Flee','Freeze','Investigate','Groom')

def verify(rows,case,ticks):
    if len(rows)!=ticks or any(int(r['tick'])!=i for i,r in enumerate(rows)):
        raise ValueError('incomplete or nonsequential trace')
    previous=None
    old_prey={}
    captured_ids=set()
    totals=Counter()
    actions=Counter()
    peak=0.0
    minimum=math.inf
    for i,r in enumerate(rows):
        if None in r or any(v is None for v in r.values()): raise ValueError(f'malformed row {i}')
        nums={k:float(r[k]) for k in ('body_x','body_y','heading','speed','hunger','energy','fear','clearance','nutrition')}
        if not all(map(math.isfinite,nums.values())): raise ValueError(f'nonfinite row {i}')
        if r['paired_equal']!='true' or r['rejected'] or abs(nums['speed'])>200+1e-9 or nums['clearance']<8: raise ValueError(f'physical, replay or capture gate {i}')
        if any(not 0<=nums[k]<=1 for k in ('hunger','energy','fear')) or r['action'] not in ACTIONS: raise ValueError(f'invalid state {i}')
        ants,flies,air=(int(r[k]) for k in ('ants','flies','airborne'))
        if not 0<=ants<=4 or not 0<=air<=flies<=4: raise ValueError(f'population cap {i}')
        state={}
        for encoded in filter(None,r['prey_state'].split(';')):
            prey_id,kind,landed,x,y,vx,vy,size=encoded.split(':')
            x,y,vx,vy,size=map(float,(x,y,vx,vy,size))
            if int(prey_id)<2**32 or prey_id in state or prey_id in captured_ids or kind not in ('Ant','Fly') or landed not in ('true','false') or not all(map(math.isfinite,(x,y,vx,vy,size))) or size<=0 or kind=='Ant' and landed!='true': raise ValueError(f'invalid prey state {i}')
            limit=22.0 if kind=='Ant' else 90.0
            if math.hypot(vx,vy)>limit+1e-8 or prey_id in old_prey and math.dist((x,y),old_prey[prey_id])>limit/60+1e-8: raise ValueError(f'prey teleport/speed {i}')
            state[prey_id]=(x,y)
        if len(state)!=ants+flies: raise ValueError(f'population/trace mismatch {i}')
        old_prey=state
        if r['request']!=r['confirmed']: raise ValueError(f'unconfirmed request {i}')
        if r['confirmed']:
            if int(r['confirmed'])<2**32 or r['confirmed'] in captured_ids or nums['nutrition'] not in (0.08,0.15) or r['action']!='Hunt' or r['phase']!='Strike': raise ValueError(f'invalid capture {i}')
            distance,radius,size,maximum=map(float,(r['proof_distance_px'],r['proof_radius_px'],r['proof_size_px'],r['proof_max_size_px']))
            if not all(map(math.isfinite,(distance,radius,size,maximum))) or not 0<=distance<=radius+1e-10 or not 0<size<maximum or r['proof_landed']!='true' or {'Ant':0.15,'Fly':0.08}.get(r['proof_kind'])!=nums['nutrition'] or r['confirmed'] in state: raise ValueError(f'invalid capture evidence {i}')
            captured_ids.add(r['confirmed'])
        elif nums['nutrition']!=0 or any(r[k] for k in ('proof_kind','proof_distance_px','proof_radius_px','proof_size_px','proof_max_size_px','proof_landed')): raise ValueError(f'unearned food/evidence {i}')
        if previous is None:
            if r['ack']: raise ValueError('unsolicited initial acknowledgement')
        else:
            if r['ack']!=previous['confirmed']: raise ValueError(f'ack mismatch {i}')
            # The current versioned three temperaments share hunger rate 0.0002/s.
            expected=min(1.0,max(0.0,float(previous['hunger'])-float(previous['nutrition']))+0.0002/60)
            if abs(nums['hunger']-expected)>2e-12: raise ValueError(f'food accounting {i}')
        for k in ('spawn_ant','spawn_fly','landings','takeoffs','lost_support'):
            v=int(r[k])
            if v<0: raise ValueError(f'negative event count {i}')
            totals[k]+=v
        actions[r['action']]+=1
        minimum=min(minimum,nums['clearance']);peak=max(peak,abs(nums['speed']))
        previous=r
    if rows[-1]['confirmed']: raise ValueError('last capture has no next-tick ack')
    if case=='ant_pursuit' and (len(captured_ids)!=1 or actions['Hunt']==0 or peak<=45): raise ValueError('controlled ant was not hunted and captured using Run')
    if case=='autonomous' and any(totals[k]==0 for k in ('spawn_ant','spawn_fly','landings')): raise ValueError('autonomous life cycle not exercised')
    return {'captures':len(captured_ids),'min_clearance':minimum,'peak':peak,**dict(totals),**{a:actions[a]/ticks for a in ACTIONS}}

def main(root):
    expected={f'{t}-{c}.csv' for t in TEMPERAMENTS for c in CASES}
    actual={p.name for p in root.glob('*.csv') if p.name!='eco-summary.csv'}
    failures=int(actual!=expected)
    summary=[]
    for t in TEMPERAMENTS:
        for c,ticks in CASES.items():
            try:
                with (root/f'{t}-{c}.csv').open() as f: rows=list(csv.DictReader(f))
                result=verify(rows,c,ticks)
                summary.append({'temperament':t,'case':c,'status':'PASS','error':'',**result})
                print(f'PASS {t}/{c} {result}')
            except (OSError,ValueError,KeyError,TypeError) as e:
                failures+=1;summary.append({'temperament':t,'case':c,'status':'FAIL','error':str(e)})
                print(f'FAIL {t}/{c}: {e}',file=sys.stderr)
    fields=['temperament','case','status','error','captures','min_clearance','peak','spawn_ant','spawn_fly','landings','takeoffs','lost_support',*ACTIONS]
    with (root/'eco-summary.csv').open('w',newline='') as f:
        writer=csv.DictWriter(f,fields);writer.writeheader();writer.writerows(summary)
    print(f'cases={len(summary)} failures={failures}')
    return int(failures!=0)
if __name__=='__main__':sys.exit(main(Path(sys.argv[1])))
