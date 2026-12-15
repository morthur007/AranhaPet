#!/usr/bin/env python3
"""I6 evidence: no guarantee of survival; explicit functional gates."""
import csv
from pathlib import Path
import sys

def rows(path):
    with path.open() as f:return list(csv.DictReader(f,delimiter='\t'))

def main():
    root=Path(sys.argv[1]); totals={}; errors=[]; result=[]
    for scenario in ('world','seed913','seed2731','ambush','courtship','single'):
        d=root/scenario
        if not (d/'survival.tsv').is_file():errors.append('missing '+scenario);continue
        life=rows(d/'survival.tsv');bio=rows(d/'biology.tsv');latest={r['id']:r for r in life}
        for id,r in latest.items():
            related=[b for b in bio if b['id']==id];b=related[-1]
            vals=[scenario,id,r['species'],b['sex'],r['health'],r['hunger'],r['meals'],r['distance_mm'],r['death'],str(max(float(x['camouflage']) for x in related)),str(max(float(x['display']) for x in related)),b['pairings']]
            result.append(vals)
            if scenario in ('world','seed913','seed2731'):
                totals[r['species']]=totals.get(r['species'],0)+int(r['meals'])
        if scenario=='single' and any(float(b['display'])>0 or b['partner']!='None' for b in bio):errors.append('solitary display')
    (root/'biology_summary.tsv').write_text('scenario\tid\tspecies\tsex\thealth\thunger\tmeals\tdistance_mm\tdeath\tmax_camouflage\tmax_display\taccepted_pairs\n'+'\n'.join('\t'.join(r) for r in result)+'\n')
    # Ecological performance is a gate across independent worlds, not an
    # individual survival guarantee. Unit tests check controlled mechanisms.
    for species in ('maratus_volans','misumena_vatia'):
        if totals.get(species,0)==0:errors.append('no spontaneous meal across independent worlds: '+species)
    print('Spontaneous meals:',totals)
    for e in errors:print('FAIL:',e)
    return bool(errors)
if __name__=='__main__':raise SystemExit(main())
