#!/usr/bin/env python3
import csv, json, math, sys
from pathlib import Path
root=Path(sys.argv[1])
names=['seed45','seed913','seed2731','scarcity','resume','uninterrupted','face','jump','wolf','corner']
records={}
for name in names:
    with (root/name/'survival.tsv').open() as f:
        rows=list(csv.DictReader(f,delimiter='\t'))
    records[name]={r['species']:r for r in rows}
    if len(records[name])!=2: raise ValueError(f'{name}: incomplete world')
with (root/'summary.tsv').open('w') as f:
    fieldnames=['scenario',*next(iter(records['seed45'].values())).keys()]
    out=csv.DictWriter(f,fieldnames=fieldnames,delimiter='\t');out.writeheader()
    for name,group in records.items():
        for r in group.values():out.writerow({'scenario':name,**r})
for name,group in records.items():
    a,b=group.values()
    n=lambda r,k:int(r[k])
    if n(a,'spawned')!=n(a,'population')+n(a,'consumed')+n(a,'carcasses'):raise ValueError(f'{name}: insect population')
    if n(a,'consumed')!=n(a,'meals')+n(b,'meals'):raise ValueError(f'{name}: insect meals')
    if n(a,'peer_meals')!=n(a,'peer_meals_individual')+n(b,'peer_meals_individual'):raise ValueError(f'{name}: social meals')
    if n(a,'peer_meals')>n(a,'peer_kills') or n(a,'peer_kills')!=sum(r['death']=='Some(Predation)' for r in (a,b)):raise ValueError(f'{name}: social conservation')
    if name in ['face','jump','wolf','corner','scarcity'] and (n(a,'spawned') or n(a,'consumed')):raise ValueError(f'{name}: fabricated insect food')
for species in records['seed45']:
    if sum(int(records[name][species]['meals']) for name in names[:3])<1:raise ValueError(f'{species}: no spontaneous insect feeding across seeds')
    if not all(float(records[name][species]['distance_mm'])>1 for name in names[:3]):raise ValueError(f'{species}: motion stopped')
if (root/'resume/fingerprint.txt').read_text()!=(root/'uninterrupted/fingerprint.txt').read_text():raise ValueError('checkpoint diverged')
if not any(r['death']!='None' for r in records['scarcity'].values()):raise ValueError('scarcity failed to produce mortality')
# Quantify the original symptom: mutual unawareness at the body guard.
# A deliberate threat display or an actual strike is not a blind lock.
with (root/'encounter_metrics.tsv').open('w') as f:
    print('scenario\tmin_distance_mm\tmax_close_s\tmax_blind_lock_s\tmax_separation_mm\tevades\tdisplays\tpeer_attacks\tpeer_jumps\tpeer_bites',file=f)
    for name in ['seed45','seed913','seed2731','face','jump','wolf','corner']:
        frames=[json.loads(line) for line in (root/name/'world.jsonl').open()]
        distances=[];close=blind=long_close=long_blind=0
        previous=None
        for frame in frames:
            a,b=frame['animals'];p,q=a['center'],b['center'];d=math.dist(p[:2],q[:2]);distances.append(d)
            live=not a['dead'] and not b['dead'];near=live and d<20
            close=close+1 if near else 0;long_close=max(close,long_close)
            stopped=previous is not None and all(math.dist(x['center'][:2],y['center'][:2])<0.005 for x,y in zip(frame['animals'],previous['animals']))
            unaware=all(x.get('social','None')=='None' for x in (a,b))
            blind=blind+1 if near and stopped and unaware else 0;long_blind=max(long_blind,blind);previous=frame
        t=frames[-1]['totals'];print(f'{name}\t{min(distances):.3f}\t{long_close/60:.3f}\t{long_blind/60:.3f}\t{max(distances):.3f}\t{t["evades"]}\t{t["displays"]}\t{t["peerAttacks"]}\t{t["peerJumps"]}\t{t["peerBites"]}',file=f)
        if name=='face' and (max(distances)<distances[0]+5 or t['peerBites']):raise ValueError('face encounter did not separate safely')
        if name in ['jump','wolf'] and t['peerAttacks']==0:raise ValueError(f'{name}: no interspecific attack intent')
        if name=='corner' and t['displays']==0:raise ValueError('corner encounter did not trigger defense')
        if long_blind>120:raise ValueError(f'{name}: blind lock lasts over two seconds')
print('Shared social world gates PASS')
