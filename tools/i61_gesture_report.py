#!/usr/bin/env python3
"""Validate actual sampled feet and signals, not just requested actions."""
import csv
import json
import sys
from pathlib import Path

def main(root):
    errors=[]; rows=[]
    for scenario in ('courtship','single','world','ambush','mixed-couple'):
        stats={}
        path=root/scenario/'world.jsonl'
        if not path.is_file(): errors.append(f'missing replay: {scenario}'); continue
        with path.open() as source:
            for line in source:
                f=json.loads(line)
                for a in f['animals']:
                    s=stats.setdefault(a['id'],{'species':a['species'],'sex':a.get('sex',''),'display':0,'max_z':0.,'receptive':0,'signal':0,'left':0,'right':0,'wait':0,'pairs':0})
                    legs=a['legs']; support=sum(l['stance'] for l in legs); length=a['length']
                    if a.get('display',0)>.10:
                        if support!=6 or any(legs[i]['stance'] or not legs[i]['joints'] for i in (2,6)):
                            errors.append(f'{scenario} tick {f["tick"]}: display without 6 supports');continue
                        s['display']+=1
                        s['max_z']=max(s['max_z'],min(legs[i]['joints'][-1][2] for i in (2,6))/length)
                    s['signal']+=a.get('signal',0)>.15
                    s['receptive']+=bool(a.get('receptive',False))
                    s['pairs']=max(s['pairs'],a.get('pairings',0))
                    if a['routine']=='Groom' and support==7:
                        for i,k in ((0,'left'),(4,'right')):
                            if not legs[i]['stance'] and legs[i]['joints'] and legs[i]['joints'][-1][2]>.025*length:s[k]+=1
                    if a['species']=='misumena_vatia' and a['phase']=='Observe' and a['routine']=='None' and support==8 and any((a['center'][0]-x)**2+(a['center'][1]-y)**2<=r*r for x,y,r,_ in f.get('patches',[])):s['wait']+=1
        for id,s in stats.items():
            rows.append([scenario,id,s['species'],s['sex'],s['display']/60,s['max_z'],s['signal']/60,s['receptive']/60,s['left']/60,s['right']/60,s['wait']/60,s['pairs']])
        if scenario=='courtship':
            male=stats.get(0,{});female=stats.get(1,{})
            if male.get('display',0)<60 or male.get('max_z',0)<.075:errors.append('no sustained physical third-pair display')
            if female.get('receptive',0)<12:errors.append('no received multimodal signal')
        if scenario=='single':
            a=stats.get(0,{})
            if min(a.get('left',0),a.get('right',0))<9:errors.append('incomplete alternating grooming')
            if a.get('display',0) or a.get('pairs',0):errors.append('solitary courtship')
    with (root/'gesture_metrics.tsv').open('w') as out:
        writer=csv.writer(out,delimiter='\t',lineterminator='\n')
        writer.writerow(['scenario','id','species','sex','display_s','max_third_pair_z_bl','signal_s','receptive_s','groom_left_s','groom_right_s','stationary_flower_s','accepted_pairs'])
        writer.writerows(rows)
    print('Checked gesture metrics:',root/'gesture_metrics.tsv')
    for e in errors[:30]:print('FAIL:',e)
    return bool(errors)
if __name__=='__main__':raise SystemExit(main(Path(sys.argv[1])))
