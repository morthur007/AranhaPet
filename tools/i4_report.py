#!/usr/bin/env python3
"""I4 invariants, independent memory/outcome metrics, and diagnostic memory maps."""
import csv
import html
import itertools
import json
import math
import sys
from pathlib import Path

root=Path(sys.argv[1])
counts={'seed45':2,'seed913':2,'seed2731':2,'group':4,'single':1,'scarcity':1,'resume':4,'uninterrupted':4,'face':2,'jump':2,'wolf':2,'corner':2}
records={}
for name,count in counts.items():
    with (root/name/'survival.tsv').open() as file:
        rows=list(csv.DictReader(file,delimiter='\t'))
    final={int(r['id']):r for r in rows}
    if set(final)!=set(range(count)):raise ValueError(f'{name}: population IDs invalid')
    records[name]=final
    a=final[0]
    n=lambda k:int(a[k])
    if n('spawned')!=n('population')+n('consumed')+n('carcasses'):raise ValueError(f'{name}: insect conservation')
    if n('consumed')!=sum(int(r['meals']) for r in final.values()):raise ValueError(f'{name}: insect meals')
    if n('peer_meals')!=sum(int(r['peer_meals_individual']) for r in final.values()) or n('peer_meals')>n('peer_kills'):raise ValueError(f'{name}: peer meals')
    if n('peer_kills')!=sum(r['death']=='Some(Predation)' for r in final.values()):raise ValueError(f'{name}: predation conservation')
    if name in {'single','scarcity','face','jump','wolf','corner'} and (n('spawned') or n('consumed')):raise ValueError(f'{name}: fabricated insect food')
    with (root/name/'learning.tsv').open() as file:
        learning=list(csv.DictReader(file,delimiter='\t'))
    if len(learning)!=4*count:raise ValueError(f'{name}: incomplete learning')
    for r in learning:
        if int(r['successes'])>int(r['attempts']) or not 0<=float(r['probability'])<=1:raise ValueError(f'{name}: impossible outcome')
        if r['skill']=='hunt' and int(r['successes'])>int(final[int(r['id'])]['meals']):raise ValueError(f'{name}: fabricated successful hunt')
    with (root/name/'peer_memory.tsv').open() as file:
        for r in csv.DictReader(file,delimiter='\t'):
            if int(r['id'])==int(r['peer']) or int(r['id']) not in final or int(r['peer']) not in final:raise ValueError(f'{name}: wrong peer memory identity')
    with (root/name/'memory.tsv').open() as file:
        cells=list(csv.DictReader(file,delimiter='\t'))
    if any(not 0<=float(r['risk'])<=1 or not -1<=float(r['food'])<=1 for r in cells):raise ValueError(f'{name}: bad memory value')
    # A final memory overlay is a diagnostic, not the animal's entire map at t=0.
    parts=['<!doctype html><meta charset="utf-8"><title>AranhaPet I4 · memória final</title><style>body{font:15px system-ui;margin:24px;background:#171b22;color:#eee}svg{background:#e1e5e0;width:100%;max-width:540px}section{display:grid;grid-template-columns:repeat(auto-fit,minmax(290px,1fr));gap:16px}</style><h1>Memória espacial ao final do ensaio</h1><p>Vermelho: risco. Verde: alimento. Azul: água observada/consumida. Cinza: regiões visitadas. Ausência de cor: sem registro. Célula de 12 mm.</p><section>']
    for id,r in final.items():
        parts.append(f'<article><h2>#{id} {html.escape(r["species"])}</h2><svg viewBox="-100 -70 200 140">')
        for c in cells:
            if int(c['id'])!=id:continue
            x,y=float(c['x_mm']),float(c['y_mm']);risk=float(c['risk']);food=float(c['food'])
            water=c['water']=='true';color='#4183ba' if water else '#ba4141' if risk>0.10 else '#3a936c' if food>0.05 else '#74818b'
            opacity=0.28+0.72*max(risk,food,0.0) if not water else 0.9
            parts.append(f'<rect x="{x-6}" y="{y-6}" width="12" height="12" fill="{color}" opacity="{opacity:.3f}" stroke="#ddd" stroke-width=".3"><title>visitas {int(c["visits"])}; risco {risk:.2f}; alimento {food:.2f}</title></rect>')
        parts.append('</svg></article>')
    (root/name/'memory.html').write_text(''.join(parts)+'</section>',encoding='utf-8')
with (root/'summary.tsv').open('w') as file:
    out=csv.DictWriter(file,fieldnames=['scenario',*records['seed45'][0]],delimiter='\t');out.writeheader()
    for name,group in records.items():
        for r in group.values():out.writerow({'scenario':name,**r})
for species in ['phidippus_regius','trochosa_ruricola']:
    all_rows=[r for name in ('seed45','seed913','seed2731','group') for r in records[name].values() if r['species']==species]
    if not any(int(r['meals'])>0 for r in all_rows):raise ValueError(f'{species}: no spontaneous feeding')
    if not any(int(r['learned_hunts'])>0 for r in all_rows):raise ValueError(f'{species}: no learned hunting outcome')
if records['scarcity'][0]['death']=='None':raise ValueError('scarcity did not cause death')
if (root/'resume/fingerprint.txt').read_text()!=(root/'uninterrupted/fingerprint.txt').read_text():raise ValueError('group checkpoint diverged')
if int(records['single'][0]['grooms'])==0 or int(records['single'][0]['inspections'])==0:raise ValueError('no solitary routines')
with (root/'encounter_metrics.tsv').open('w') as file:
    print('scenario\tpair\tmin_distance_mm\tmax_close_s\tmax_blind_lock_s\tmax_separation_mm',file=file)
    for name in ('seed45','seed913','seed2731','group','single','face','jump','wolf','corner'):
        pairs=list(itertools.combinations(range(counts[name]),2));m={pair:{'min':float('inf'),'max':0.0,'close':0,'blind':0,'long_close':0,'long_blind':0} for pair in pairs};prev=None;initial=None;last=None
        with (root/name/'world.jsonl').open() as trace:
            for line in trace:
                f=json.loads(line);animals=f['animals'];last=f
                if initial is None:initial=f
                if [a['id'] for a in animals]!=list(range(counts[name])):raise ValueError('unstable IDs')
                for a in animals:
                    peer=a.get('socialPeer')
                    if peer is not None and (peer==a['id'] or peer not in range(counts[name])):raise ValueError('bad social peer')
                for pair in pairs:
                    i,j=pair;a,b=animals[i],animals[j];r=m[pair];d=math.dist(a['center'][:2],b['center'][:2]);r['min']=min(r['min'],d);r['max']=max(r['max'],d)
                    near=not a['dead'] and not b['dead'] and d<20
                    unaware=all(x['social']=='None' for x in (a,b))
                    stopped=prev is not None and all(math.dist(animals[k]['center'][:2],prev['animals'][k]['center'][:2])<0.005 for k in pair)
                    r['close']=r['close']+1 if near else 0;r['blind']=r['blind']+1 if near and unaware and stopped else 0
                    r['long_close']=max(r['long_close'],r['close']);r['long_blind']=max(r['long_blind'],r['blind'])
                prev=f
        if last is None:raise ValueError(f'{name}: empty trace')
        for pair,r in m.items():
            print(f'{name}\t{pair[0]}:{pair[1]}\t{r["min"]:.3f}\t{r["long_close"]/60:.3f}\t{r["long_blind"]/60:.3f}\t{r["max"]:.3f}',file=file)
            if r['long_blind']>120:raise ValueError(f'{name}: pair {pair} blind lock >2 s')
        t=last['totals']
        if name=='face' and (m[(0,1)]['max']<math.dist(initial['animals'][0]['center'][:2],initial['animals'][1]['center'][:2])+5 or t['peerBites']):raise ValueError('face encounter regression')
        if name in ('jump','wolf') and t['peerAttacks']==0:raise ValueError(f'{name}: no attack intent')
        if name=='corner' and t['displays']==0:raise ValueError('corner defense regression')
print('I4: conservation, identity, learning, routines, scarcity and checkpoint gates PASS')
