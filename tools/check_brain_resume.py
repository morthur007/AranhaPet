#!/usr/bin/env python3
"""Streaming gate for the spatial/jump soak; no locomotion approximation."""
import argparse
import csv
import json
import math
from collections import Counter, deque
from pathlib import Path

ACTIONS = ('Rest','Explore','Observe','Hunt','Flee','Freeze','Investigate','Groom')
DRIVES = ('hunger','energy','fear','curiosity','boredom','alertness','shelter_need','silk')
GATES = ('Active','QuietOrWorld','CapturePending','LowEnergy','Cooldown','NotStopped','NotGoal','MissingRail','NotForward','NotAction','NoLandedFly','MovingOrRange','LandingRange','CaptureGeometry','FieldOfView','PreflightRejected','PreparingHunt','Launched')

def scheduled_quiet_interrupt(tick, row):
    # brain_resume.rs: quiet = tick % 7200 >= 6000. Only exempt the
    # externally mandated Rest/Hold transition at the rising edge, never
    # arbitrary A-B-A inside quiet time or a reflex-free utility oscillation.
    return (tick % 7200 == 6000 and row['action'] == 'Rest'
            and row['phase'] == 'Hold' and row['goal'] == 'Hold'
            and row['jump_gate'] == 'QuietOrWorld'
            and row['mode'] == 'ground' and row['reflex'] == 'false')


def check(rows, ticks, full=False, cost=1.0):
    actions, gates, hunt_gates, events = Counter(), Counter(), Counter(), Counter()
    errors=[]; previous=None; n=0; captured=set(); jumps=0; active=None
    eligible_ticks=hunt_eligible=near_ticks=routed_ticks=0
    ground_min=math.inf; high=0; latency=[]; spent=0.0; last_food=-1; max_gap=0
    transitions=deque(maxlen=3); window=deque(); moving=0; distance=0.0
    quiet_interruptions=[]
    # Association is observational: a capture after a hunt landing of same ID
    # within 2 seconds; not a claim that the jump caused the capture.
    recent_hunt=None; postjump=0; preparation_ticks=0
    for i,r in enumerate(rows):
        n=i+1
        if int(r['tick'])!=i or None in r or any(v is None for v in r.values()): raise ValueError(f'bad row {i}')
        if r['action'] not in ACTIONS or r['jump_gate'] not in GATES: raise ValueError(f'unknown state {i}')
        v={k:float(r[k]) for k in (*DRIVES,'x','y','speed','hunt_score','preload_energy','jump_debit','spent','nutrition','elapsed_ms')}
        if not all(math.isfinite(x) for x in v.values()) or any(not 0<=v[k]<=1 for k in (*DRIVES,'hunt_score')): raise ValueError(f'invalid state {i}')
        if r['paired']!='true' or r['blocked']!='false' or r['request']!=r['confirmed']: raise ValueError(f'paired/route/capture {i}')
        if any(r[k] not in ('true','false') for k in ('stopped','reflex','landed')): raise ValueError(f'boolean {i}')
        if r['reflex']=='true' and r['action'] not in ('Flee','Freeze'): raise ValueError(f'reflex {i}')
        if r['jump_gate']=='PreparingHunt':
            if r['mode']!='ground' or r['action']!='Hunt' or r['phase']!='Strike' or r['goal']!='Hold' or r['reflex']!='false' or r['request'] or not r['target']:
                raise ValueError(f'invalid deliberate preparation {i}')
            preparation_ticks+=1
            if preparation_ticks>120 or (preparation_ticks>1 and previous['target']!=r['target']):
                raise ValueError(f'preparation deadline or target identity {i}')
        else:
            preparation_ticks=0
        if r['mode']=='ground':
            if active is not None or r['launch'] or r['landed']=='true' or abs(v['speed'])>200+1e-9 or not math.isfinite(float(r['clearance'])) or float(r['clearance'])<8: raise ValueError(f'ground contract {i}')
            ground_min=min(ground_min,float(r['clearance']))
        elif r['mode']=='jump':
            if r['confirmed'] or r['ack'] or r['clearance']: raise ValueError(f'air capture/clearance {i}')
            if r['launch']:
                if active is not None or r['launch'] not in ('Hunt','Flee') or r['launch']!=r['action'] or r['jump_gate']!='Launched' or v['preload_energy']<=0: raise ValueError(f'launch {i}')
                if (r['launch']=='Hunt')!=bool(r['launch_target']): raise ValueError(f'launch target {i}')
                active=(r['launch'],r['launch_target']);jumps+=1;events['jump_'+r['launch']]+=1
            elif active is None or r['jump_gate']!='Active': raise ValueError(f'orphan jump {i}')
            if r['landed']=='true':
                if active[0]=='Hunt': recent_hunt=(active[1],i)
                active=None;events['jump_landings']+=1
        else: raise ValueError(f'mode {i}')
        if not r['launch'] and v['preload_energy']!=0: raise ValueError(f'unearned preload {i}')
        # All current temperaments share energy_move=0.004/s and run=200 u/s.
        debit=cost*0.004*v['preload_energy']/20000
        if abs(v['jump_debit']-debit)>2e-12 or abs(v['spent']-spent-debit)>3e-12: raise ValueError(f'energy ledger {i}')
        spent=v['spent']
        if previous is None:
            energy=max(0.0,.85-.0001/60)-debit
            if r['ack']: raise ValueError('unsolicited ack')
            hunger=min(1.0,0.45+0.0002/60)
            dist=math.dist((1100,700),(v['x'],v['y']))
        else:
            resting=previous['stopped']=='true' and previous['phase']=='Hold' and previous['action'] in ('Rest','Groom')
            rate=.007 if resting else -.0001-.004*min(abs(float(previous['speed']))/200,1.0)
            energy=min(1.0,max(0.0,float(previous['energy'])+rate/60))-debit
            if r['ack']!=previous['confirmed']: raise ValueError(f'ack {i}')
            hunger=min(1.0,max(0.0,float(previous['hunger'])-float(previous['nutrition']))+0.0002/60)
            dist=math.dist((float(previous['x']),float(previous['y'])),(v['x'],v['y']))
        if abs(v['energy']-energy)>3e-12: raise ValueError(f'drive energy accounting {i}')
        if abs(v['hunger']-hunger)>2e-12: raise ValueError(f'food ledger {i}')
        if r['mode']=='ground' and dist>200/60+1e-8: raise ValueError(f'ground teleport {i}')
        if r['confirmed']:
            pid=r['confirmed'];proof=[float(r[k]) for k in ('proof_distance','proof_radius','proof_size','proof_max')]
            if int(pid)<2**32 or pid in captured or r['action']!='Hunt' or r['phase']!='Strike' or not all(map(math.isfinite,proof)) or not 0<=proof[0]<=proof[1]+1e-10 or not 0<proof[2]<proof[3] or r['proof_landed']!='true' or v['nutrition'] not in (.08,.15): raise ValueError(f'capture proof {i}')
            captured.add(pid);max_gap=max(max_gap,i-last_food);last_food=i
            if recent_hunt and recent_hunt[0]==pid and i-recent_hunt[1]<=120: postjump+=1
        elif v['nutrition'] or any(r[k] for k in ('proof_distance','proof_radius','proof_size','proof_max','proof_landed')): raise ValueError(f'unearned capture {i}')
        ants,flies,air=(int(r[k]) for k in ('ants','flies','airborne'))
        if not 0<=ants<=4 or not 0<=air<=flies<=4: raise ValueError(f'population {i}')
        vis,eligible,routed=(int(r[k]) for k in ('visible_prey','eligible_prey','routed_prey'))
        routed_ticks+=routed>0
        if not 0<=routed<=eligible<=vis<=8 or bool(r['nearest_mouth'])!=bool(eligible): raise ValueError(f'opportunity {i}')
        if eligible:
            nearest=float(r['nearest_mouth'])
            if not math.isfinite(nearest) or nearest<0: raise ValueError(f'mouth distance {i}')
            eligible_ticks+=1;hunt_eligible+=r['action']=='Hunt';near_ticks+=nearest<=16.159060329
        for k in ('spawn_ant','spawn_fly','fly_landings','takeoffs'):
            count=int(r[k]);
            if count<0: raise ValueError(f'negative event {i}')
            events[k]+=count
        if not transitions or transitions[-1][1]!=r['action']:
            transitions.append((i,r['action'],r['reflex']=='true'))
            if len(transitions)==3:
                a,b,c=transitions
                if a[1]==c[1] and c[0]-b[0]<120 and not any(x[2] for x in transitions):
                    if scheduled_quiet_interrupt(i, r):
                        quiet_interruptions.append(i)
                    elif len(errors)<20:
                        errors.append(f'A-B-A {i}')
        wants=int(r['goal'] in ('GoTo','Follow') or r['mode']=='jump')
        window.append((wants,dist));moving+=wants;distance+=dist
        if len(window)>7200:
            w,d=window.popleft();moving-=w;distance-=d
        if len(window)==7200 and moving>=6480 and distance<6 and 'watchdog' not in errors: errors.append('watchdog')
        actions[r['action']]+=1;gates[r['jump_gate']]+=1
        if r['action']=='Hunt' and r['phase']=='Strike':hunt_gates[r['jump_gate']]+=1
        high+=v['hunger']>=.99;latency.append(v['elapsed_ms']);previous=r
    if not ticks<=n<=ticks+240 or previous is None or previous['confirmed'] or active is not None or jumps!=events['jump_landings']: raise ValueError('incomplete session')
    max_gap=max(max_gap,n-1-last_food)
    if full:
        if not captured: errors.append('no spontaneous capture')
        if high/n>.5: errors.append('hunger saturation')
        if max(actions.values())/n>.9: errors.append('action dominance')
        if any(events[k]==0 for k in ('spawn_ant','spawn_fly','fly_landings')): errors.append('incomplete ecology')
    latency.sort()
    return dict(ticks=n, captures=len(captured), postjump_associations=postjump, max_food_gap_s=max_gap/60, ground_min=ground_min if math.isfinite(ground_min) else None, hunger_high_fraction=high/n, spent=spent, eligible_ticks=eligible_ticks, routed_ticks=routed_ticks, scheduled_quiet_interruptions=quiet_interruptions, hunt_eligible_ticks=hunt_eligible, near_mouth_ticks=near_ticks, actions=dict(actions), gates=dict(gates), hunt_strike_gates=dict(hunt_gates), events=dict(events), p99_ms=latency[math.ceil(.99*n)-1], peak_ms=latency[-1], errors=errors)

def main():
    p=argparse.ArgumentParser();p.add_argument('root',type=Path);p.add_argument('seconds',type=int);p.add_argument('seed',type=int);p.add_argument('cost',type=float);a=p.parse_args()
    results={};failed=False
    for name in ('generic','bold','shy'):
        try:
            with (a.root/f'{name}-{a.seed}.csv').open() as f: r=check(csv.DictReader(f),a.seconds*60,a.seconds==3600,a.cost)
        except (OSError,KeyError,ValueError,TypeError) as e:r={'errors':[str(e)]}
        results[name]=r;failed|=bool(r['errors']);print(name,json.dumps(r,ensure_ascii=False))
    (a.root/'review.json').write_text(json.dumps(results,indent=2)+'\n')
    return int(failed)
if __name__=='__main__':raise SystemExit(main())
