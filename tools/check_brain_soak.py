#!/usr/bin/env python3
"""B4a independent streaming gate, retaining diagnostic metrics on failures."""
import argparse
import csv
import math
from collections import Counter, deque
from pathlib import Path

ACTIONS = ('Rest','Explore','Observe','Hunt','Flee','Freeze','Investigate','Groom')
PHASES = ('Start','Approach','Stalk','Strike','Eat','Face','Hold')
DRIVES = ('hunger','energy','fear','curiosity','boredom','alertness','shelter_need','silk')
TEMPERAMENTS = ('generic','bold','shy')
GOALS = ('GoTo','Follow','Face','Hold')
EVENTS = ('spawn_ant','spawn_fly','landings','takeoffs','lost_support')
DEFENSIVE = ('Flee','Freeze')


def check(rows, ticks, full=False):
    previous = None
    old_prey = {}
    captured = set()
    actions, totals = Counter(), Counter()
    transitions = deque(maxlen=3)
    window = deque()
    moving_sum = distance_sum = 0
    n = 0
    minimum = math.inf
    peak = hunger_high = stopped = 0
    last_food = -1
    max_food_gap = 0
    total_distance = 0.0
    errors = []
    for i,r in enumerate(rows):
        n=i+1
        if None in r or any(v is None for v in r.values()) or int(r['tick']) != i:
            raise ValueError(f'malformed/nonsequential row {i}')
        if i > ticks or (i == ticks and (previous is None or not previous['confirmed'])):
            raise ValueError('unexpected extra tick')
        nums={k:float(r[k]) for k in (*DRIVES,'body_x','body_y','heading','speed','clearance','nutrition','s')}
        if not all(map(math.isfinite,nums.values())) or any(not 0<=nums[k]<=1 for k in DRIVES):
            raise ValueError(f'invalid numerical state {i}')
        if r['action'] not in ACTIONS or r['phase'] not in PHASES or r['goal'] not in GOALS:
            raise ValueError(f'unknown behavioral state {i}')
        scores = [x.split(':') for x in r['scores'].split(';') if x]
        if len(scores)!=8 or {x[0] for x in scores}!=set(ACTIONS) or any(len(x)!=2 or not 0<=float(x[1])<=1 for x in scores):
            raise ValueError(f'invalid decision scores at {i}')
        if r['goal'] in ('GoTo','Follow') and (not r['rail'] or r['pace'] not in ('Creep','Walk','Run')):
            raise ValueError(f'invalid locomotor goal {i}')
        if any(r[k] not in ('true','false') for k in ('stopped','reflex','blocked','transferred','paired_equal')):
            raise ValueError(f'invalid boolean at {i}')
        if r['paired_equal']!='true' or r['blocked']!='false' or int(r['clamps'])!=0 or r['rejected'] or nums['clearance']<8 or abs(nums['speed'])>200+1e-9:
            raise ValueError(f'physical/replay/route/capture rejection at {i}')
        if r['reflex']=='true' and r['action'] not in DEFENSIVE:
            raise ValueError(f'nondefensive reflex at {i}')
        if r['stopped']=='true' and abs(nums['speed'])>1e-8:
            raise ValueError(f'false stop at {i}')
        ants,flies,air=(int(r[k]) for k in ('ants','flies','airborne'))
        if not 0<=ants<=4 or not 0<=air<=flies<=4:
            raise ValueError(f'population cap at {i}')
        state={}
        for encoded in filter(None,r['prey_state'].split(';')):
            pid,kind,landed,x,y,vx,vy,size=encoded.split(':')
            x,y,vx,vy,size=map(float,(x,y,vx,vy,size))
            if int(pid)<2**32 or pid in state or pid in captured or kind not in ('Ant','Fly') or landed not in ('true','false') or not all(map(math.isfinite,(x,y,vx,vy,size))) or size<=0 or (kind=='Ant' and landed!='true'):
                raise ValueError(f'invalid prey at {i}')
            limit=22.0 if kind=='Ant' else 90.0
            if math.hypot(vx,vy)>limit+1e-8 or (pid in old_prey and math.dist((x,y),old_prey[pid][:2])>limit/60+1e-8):
                raise ValueError(f'prey teleport/speed at {i}')
            state[pid]=(x,y,kind,landed)
        if sum(v[2]=='Ant' for v in state.values())!=ants or sum(v[2]=='Fly' for v in state.values())!=flies or sum(v[3]=='false' for v in state.values())!=air:
            raise ValueError(f'population/trace mismatch at {i}')
        if r['request']!=r['confirmed']:
            raise ValueError(f'unconfirmed request at {i}')
        if r['confirmed']:
            pid=r['confirmed']
            if int(pid)<2**32 or pid in captured or pid in state or r['action']!='Hunt' or r['phase']!='Strike':
                raise ValueError(f'invalid capture at {i}')
            distance,radius,size,maximum=map(float,(r['proof_distance_px'],r['proof_radius_px'],r['proof_size_px'],r['proof_max_size_px']))
            if not all(map(math.isfinite,(distance,radius,size,maximum))) or not 0<=distance<=radius+1e-10 or not 0<size<maximum or r['proof_landed']!='true' or {'Ant':0.15,'Fly':0.08}.get(r['proof_kind'])!=nums['nutrition']:
                raise ValueError(f'invalid capture evidence at {i}')
            captured.add(pid)
            max_food_gap=max(max_food_gap,i-last_food)
            last_food=i
        elif nums['nutrition']!=0 or any(r[k] for k in ('proof_kind','proof_distance_px','proof_radius_px','proof_size_px','proof_max_size_px','proof_landed')):
            raise ValueError(f'unearned nutrition/evidence at {i}')
        if previous is None:
            if r['ack']:
                raise ValueError('unsolicited initial acknowledgement')
            dist=math.dist((1000,700),(nums['body_x'],nums['body_y']))
            expected=min(1.0,0.45+0.0002/60)
        else:
            if r['ack']!=previous['confirmed']:
                raise ValueError(f'ack mismatch at {i}')
            expected=min(1.0,max(0.0,float(previous['hunger'])-float(previous['nutrition']))+0.0002/60)
            dist=math.dist((nums['body_x'],nums['body_y']),(float(previous['body_x']),float(previous['body_y'])))
        if abs(nums['hunger']-expected)>2e-12:
            raise ValueError(f'hunger accounting at {i}')
        # Fixed world in this protocol: no window displacement is allowed.
        if dist>200/60+1e-8:
            raise ValueError(f'body teleport at {i}')
        old_prey=state
        for k in EVENTS:
            value=int(r[k])
            if value<0:
                raise ValueError(f'negative event count at {i}')
            totals[k]+=value
        if not transitions or transitions[-1][1]!=r['action']:
            transitions.append((i,r['action'],r['reflex']=='true'))
            if len(transitions)==3:
                a,b,c=transitions
                if a[1]==c[1] and c[0]-b[0]<120 and not any(x[2] for x in transitions):
                    # Retain metrics rather than stop at first behavioral issue.
                    if len(errors)<20: errors.append(f'non-reflex A-B-A at {i}: {a[1]}/{b[1]}/{c[1]}')
        wants=int(r['goal'] in ('GoTo','Follow'))
        window.append((wants,dist))
        moving_sum+=wants; distance_sum+=dist
        if len(window)>7200:
            old_move,old_dist=window.popleft();moving_sum-=old_move;distance_sum-=old_dist
        if len(window)==7200 and moving_sum>=6480 and distance_sum<6 and not any('watchdog' in x for x in errors):
            errors.append(f'watchdog: 120s of locomotion without progress at {i}')
        total_distance+=dist
        hunger_high+=nums['hunger']>=.99
        stopped+=r['stopped']=='true'
        actions[r['action']]+=1
        minimum=min(minimum,nums['clearance']);peak=max(peak,abs(nums['speed']))
        previous=r
    if n not in (ticks,ticks+1) or previous is None or previous['confirmed']:
        raise ValueError(f'incomplete trace or undrained capture: {n}/{ticks}')
    max_food_gap=max(max_food_gap,n-1-last_food)
    if full:
        if not captured: errors.append('no spontaneous capture in one hour')
        if hunger_high/n>0.50: errors.append('hunger >= 0.99 for over half the session')
        if max(actions.values())/n>0.90: errors.append('single action > 90% of session')
        if any(totals[k]==0 for k in ('spawn_ant','spawn_fly','landings')): errors.append('incomplete ecological life cycle')
    return {'ticks':n,'captures':len(captured),'hunger_high_fraction':hunger_high/n,'max_food_gap_s':max_food_gap/60,'stopped_fraction':stopped/n,'distance_u':total_distance,'min_clearance':minimum,'peak':peak,**{k:totals[k] for k in EVENTS},**{a:actions[a]/n for a in ACTIONS},'errors':'; '.join(errors)}


def main(root, seconds):
    rows=[]
    failures=0
    for t in TEMPERAMENTS:
        try:
            with (root/f'{t}.csv').open() as f:
                metrics=check(csv.DictReader(f),seconds*60,seconds==3600)
            ok=not metrics['errors']
            rows.append({'temperament':t,'status':'PASS' if ok else 'FAIL',**metrics})
            failures+=not ok
            print(t,rows[-1])
        except (OSError,ValueError,KeyError,TypeError) as e:
            failures+=1;rows.append({'temperament':t,'status':'FAIL','errors':str(e)})
            print(f'FAIL {t}: {e}')
    fields=['temperament','status','ticks','captures','hunger_high_fraction','max_food_gap_s','stopped_fraction','distance_u','min_clearance','peak',*EVENTS,*ACTIONS,'errors']
    with (root/'soak-summary.csv').open('w',newline='') as f:
        w=csv.DictWriter(f,fields);w.writeheader();w.writerows(rows)
    # Diagnostic, not a replacement for event-by-event traces.
    colors=['#64748b','#0d9488','#2563eb','#7c3aed','#dc2626','#ea580c','#0891b2','#a3a3a3']
    svg=['<svg xmlns="http://www.w3.org/2000/svg" width="900" height="250" viewBox="0 0 900 250">','<rect width="900" height="250" fill="white"/>','<g font-family="sans-serif" font-size="13" fill="#1e293b">','<text x="20" y="24" font-size="17">B4a · real motor activity budget</text>']
    for i,r in enumerate(rows):
        y=44+44*i;x=100
        svg.append(f'<text x="20" y="{y+17}">{r["temperament"]}</text>')
        for a,c in zip(ACTIONS,colors):
            width=680*r.get(a,0)
            svg.append(f'<rect x="{x:.3f}" y="{y}" width="{width:.3f}" height="24" fill="{c}"/>');x+=width
        svg.append(f'<text x="790" y="{y+17}">{r["status"]}</text>')
    for i,(a,c) in enumerate(zip(ACTIONS,colors)):
        x=20+108*(i%8);svg.append(f'<rect x="{x}" y="195" width="11" height="11" fill="{c}"/><text x="{x+15}" y="205">{a}</text>')
    svg.append('<text x="20" y="237">Percentages reflect requested action, not continuous physical motion. See stopped_fraction in CSV.</text></g></svg>')
    (root/'soak-etogram.svg').write_text('\n'.join(svg))
    return int(failures!=0)

if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('root',type=Path);parser.add_argument('--seconds',type=int,default=3600)
    args=parser.parse_args();raise SystemExit(main(args.root,args.seconds))
