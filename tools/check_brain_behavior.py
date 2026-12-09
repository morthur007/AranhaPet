#!/usr/bin/env python3
"""Independent trace gate for B2, not just a first-action smoke test."""
import csv
import math
import sys
from collections import Counter
from pathlib import Path

TEMPERAMENTS = ('generic', 'bold', 'shy')
CASES = {'lingering_cursor':1800, 'escape_vibration':900, 'medium_cursor':600,
         'quiet_hold':600, 'rest_near':900, 'observe_remote':900, 'moving_fly':1800,
         'airborne_fly':600, 'unreachable_fly':600, 'oversized_fly':600,
         'prey_and_threat':1800, 'groom':600, 'explore_T':3600}
ACTIONS = ('Rest','Explore','Observe','Hunt','Flee','Freeze','Investigate','Groom')
PHASES = ('Start','Approach','Stalk','Strike','Eat','Face','Hold')
DRIVES = ('hunger','energy','fear','curiosity','boredom','alertness','shelter_need')
BOOLS = ('stopped','arrived','blocked','transferred','capture','ack','reflex','threat_input','prey_input','prey_landed')
DEFENSIVE = {'Flee','Freeze'}
COLORS = dict(zip(ACTIONS, ('#64748b','#0d9488','#2563eb','#7c3aed','#dc2626','#ea580c','#0891b2','#a3a3a3')))


def read_trace(path, ticks):
    with path.open() as f:
        rows = list(csv.DictReader(f))
    if len(rows) != ticks or any(int(r['tick']) != i for i,r in enumerate(rows)):
        raise ValueError(f'incomplete/duplicate ticks: {len(rows)} != {ticks}')
    previous = None
    changes = []
    for i,r in enumerate(rows):
        if None in r or any(v is None for v in r.values()):
            raise ValueError(f'malformed CSV row at {i}')
        if r['action'] not in ACTIONS or r['phase'] not in PHASES:
            raise ValueError(f'unknown action or phase at {i}')
        if r['goal'] not in ('GoTo','Follow','Face','Hold') or r['rail']=='window:tiny':
            raise ValueError(f'invalid goal at {i}')
        if any(r[k] not in ('true','false') for k in BOOLS):
            raise ValueError(f'invalid boolean at {i}')
        if not all(0 <= float(r[k]) <= 1 for k in DRIVES):
            raise ValueError(f'drive bounds at {i}')
        if not all(math.isfinite(float(r[k])) for k in ('body_x','body_y','heading','speed','goal_s','prey_x','prey_y','clearance')):
            raise ValueError(f'nonfinite trace at {i}')
        if float(r['clearance'])<8 or abs(float(r['speed']))>200+1e-9:
            raise ValueError(f'physical envelope at {i}')
        if r['blocked']=='true':
            raise ValueError(f'unexpected blocked/rejected route at {i}')
        if r['reflex']=='true' and r['action'] not in DEFENSIVE:
            raise ValueError(f'nondefensive action with active reflex at {i}')
        if r['capture']=='true' and (r['prey_input']!='true' or r['prey_landed']!='true' or r['action']!='Hunt' or r['phase']!='Strike'):
            raise ValueError(f'invalid capture request at {i}')
        if previous is not None:
            if (r['ack']=='true') != (previous['capture']=='true'):
                raise ValueError(f'capture acknowledgement mismatch at {i}')
            if r['ack']=='true':
                if not float(r['hunger'])<float(previous['hunger']):
                    raise ValueError(f'ack did not feed at {i}')
            elif float(r['hunger'])+1e-9<float(previous['hunger']):
                raise ValueError(f'hunger fell without ack at {i}')
        elif r['ack']=='true':
            raise ValueError('unsolicited initial acknowledgement')
        if not changes or changes[-1][1]!=r['action']:
            changes.append((i,r['action'],r['reflex']=='true'))
            if len(changes)>=3:
                a,b,c=changes[-3:]
                if a[1]==c[1] and c[0]-b[0]<120 and not any(x[2] for x in (a,b,c)):
                    raise ValueError(f'non-reflex A-B-A flapping at {i}: {a[1]}/{b[1]}/{c[1]}')
        previous=r
    if rows[-1]['capture']=='true':
        raise ValueError('capture at final tick without ack')
    return rows


def contract(rows, temperament, case):
    first=rows[0]
    captures=sum(r['capture']=='true' for r in rows)
    acks=sum(r['ack']=='true' for r in rows)
    capture=captures==acks==1
    actions=Counter(r['action'] for r in rows)
    hold=lambda a: sum(r['action']==a and r['phase']=='Hold' and r['goal']=='Hold' and r['stopped']=='true' for r in rows)
    defensive=lambda: all(r['action'] in DEFENSIVE for r in rows if r['threat_input']=='true')
    flee=[r for r in rows if r['action']=='Flee']
    if case=='lingering_cursor': ok=first['action']=='Freeze' and defensive() and actions['Flee']+actions['Freeze']>=360
    elif case=='escape_vibration': ok=first['action']=='Flee' and len(flee)>=30 and max((abs(float(r['speed'])) for r in flee),default=0)>=80 and max((float(r['body_x']) for r in flee),default=0)>=1060 and min((float(r['body_x']) for r in flee),default=1000)>=1000-1e-8 and any(r['goal']=='GoTo' and r['pace']=='Run' for r in flee)
    elif case=='medium_cursor': ok=(first['reflex']=='false' and first['action'] not in DEFENSIVE) if temperament=='bold' else (first['reflex']=='true' and first['action']=='Freeze')
    elif case=='quiet_hold': ok=first['action']=='Rest' and hold('Rest')>=590 and max(abs(float(r['speed'])) for r in rows)<=1e-8 and float(rows[-1]['energy'])>float(first['energy'])
    elif case=='rest_near': ok=first['action']=='Rest' and any(r['action']=='Rest' and r['phase']=='Approach' for r in rows) and hold('Rest')>=120 and float(rows[-1]['energy'])>float(first['energy'])
    elif case=='observe_remote': ok=first['action']=='Observe' and any(r['action']=='Observe' and r['phase']=='Face' for r in rows) and hold('Observe')>0
    elif case=='moving_fly': ok=first['action']=='Hunt' and capture
    elif case in ('airborne_fly','unreachable_fly','oversized_fly'): ok=actions['Hunt']==0 and captures==acks==0
    elif case=='prey_and_threat': ok=first['action']=='Freeze' and defensive() and capture and all(int(r['tick'])>=4 for r in rows if r['capture']=='true')
    elif case=='groom': ok=first['action']=='Groom' and hold('Groom')>=120
    elif case=='explore_T':
        # The T fixture's right rail begins at x=1200; arriving within 6 u of
        # that junction is not a visit. Require an exclusive right-side pose.
        right_exclusive=any((float(r['body_x'])>1231.0 or float(r['body_y'])>1031.0) and int(r['visit_right'])>0 for r in rows)
        ok=first['action']=='Explore' and int(rows[-1]['visit_left'])>0 and int(rows[-1]['visit_right'])>0 and any(r['transferred']=='true' for r in rows) and right_exclusive
    else: raise AssertionError(case)
    if case not in ('moving_fly','prey_and_threat') and captures!=0: ok=False
    if not ok: raise ValueError(f'behavior contract failed (first={first["action"]}, reflex={first["reflex"]}, captures={captures}/{acks}, holds={hold("Rest")}/{hold("Observe")}/{hold("Groom")}, actions={dict(actions)})')
    return {'first':first['action'],'reflex':first['reflex'],'capture':captures,'rest_hold':hold('Rest'),'observe_hold':hold('Observe'),'groom_hold':hold('Groom'),'flee_ticks':len(flee),'min_clearance':min(float(r['clearance']) for r in rows),'peak':max(abs(float(r['speed'])) for r in rows),'transfers':sum(r['transferred']=='true' for r in rows)}


def render(root,traces):
    # Timeline includes phase/physical stop distinction. One row per trace,
    # legend and note; not an estimate of free-running activity budgets.
    height=100+27*len(traces)
    svg=[f'<svg xmlns="http://www.w3.org/2000/svg" width="1300" height="{height}" viewBox="0 0 1300 {height}">',f'<rect width="1300" height="{height}" fill="white"/>','<g font-family="sans-serif" font-size="12" fill="#1e293b">','<text x="20" y="22" font-size="18">B2 — real motor: action / physically stopped</text>']
    for n,(temperament,case,rows) in enumerate(traces):
        y=35+27*n
        svg.append(f'<text x="20" y="{y+13}">{temperament} · {case}</text>')
        start=0
        for i in range(1,len(rows)+1):
            if i==len(rows) or (rows[i]['action'],rows[i]['phase'],rows[i]['stopped'])!=(rows[start]['action'],rows[start]['phase'],rows[start]['stopped']):
                x=230+1040*start/len(rows);w=1040*(i-start)/len(rows);r=rows[start]
                svg.append(f'<rect x="{x:.3f}" y="{y}" width="{w:.3f}" height="18" fill="{COLORS[r["action"]]}"/>')
                if r['stopped']=='true' and r['phase']=='Hold':svg.append(f'<rect x="{x:.3f}" y="{y+14}" width="{w:.3f}" height="4" fill="#111827"/>')
                start=i
        for r in rows:
            if r['capture']=='true':
                x=230+1040*int(r['tick'])/len(rows)
                svg.append(f'<path d="M{x:.3f} {y-2}v22" stroke="#111827" stroke-width="1.4"/>')
    y=height-42
    for n,a in enumerate(ACTIONS):
        x=20+155*n;svg.append(f'<rect x="{x}" y="{y}" width="12" height="12" fill="{COLORS[a]}"/><text x="{x+16}" y="{y+11}">{a}</text>')
    svg.append(f'<text x="20" y="{height-10}">Black lower stripe = Hold + physical rest; vertical black mark = capture request; rows use their own duration.</text></g></svg>')
    (root/'behavior-etogram.svg').write_text('\n'.join(svg))


def main(root):
    expected={f'{t}-{c}.csv' for t in TEMPERAMENTS for c in CASES}
    actual={p.name for p in root.glob('*.csv') if p.name not in ('behavior-summary.csv','behavior-etogram.csv')}
    if actual!=expected:
        print(f'trace set mismatch: missing={sorted(expected-actual)}, extra={sorted(actual-expected)}',file=sys.stderr)
    failures=int(actual!=expected)
    traces=[];summary=[];etogram=[]
    for t in TEMPERAMENTS:
        for c,n in CASES.items():
            try:
                rows=read_trace(root/f'{t}-{c}.csv',n)
                traces.append((t,c,rows))
                counts=Counter(r['action'] for r in rows)
                etogram.append({'temperament':t,'case':c,'ticks':n,**{a:counts[a]/n for a in ACTIONS}})
                metrics=contract(rows,t,c)
                summary.append({'temperament':t,'case':c,'status':'PASS','error':'',**metrics})
                print(f'PASS {t}/{c} {metrics}')
            except (ValueError,KeyError,OSError,TypeError) as e:
                failures+=1
                summary.append({'temperament':t,'case':c,'status':'FAIL','error':str(e)})
                print(f'FAIL {t}/{c}: {e}',file=sys.stderr)
    fields=['temperament','case','status','error','first','reflex','capture','rest_hold','observe_hold','groom_hold','flee_ticks','min_clearance','peak','transfers']
    with (root/'behavior-summary.csv').open('w',newline='') as f:
        w=csv.DictWriter(f,fields);w.writeheader();w.writerows(summary)
    with (root/'behavior-etogram.csv').open('w',newline='') as f:
        w=csv.DictWriter(f,['temperament','case','ticks',*ACTIONS]);w.writeheader();w.writerows(etogram)
    render(root,traces)
    print(f'cases={len(summary)}, complete_traces={len(traces)}, ticks={sum(len(r) for _,_,r in traces)}, failures={failures}')
    return int(failures!=0)

if __name__=='__main__':
    sys.exit(main(Path(sys.argv[1])))
