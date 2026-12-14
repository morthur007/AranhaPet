#!/usr/bin/env python3
"""R5.1 diagnostics using the original R4 anatomical replay renderer.

Complete touchdown-to-touchdown cycles in the valid prefix only. AEP and
PEP are longitudinal foot coordinates relative to the body center, in BL,
not home-relative window offsets. The CM is the existing R5 estimate.
"""
import argparse
import csv
import html
import json
import math
from pathlib import Path
import statistics

import es_r4_html as replay


def mean(values):
    return statistics.mean(values) if values else None


def convex_hull(points):
    p = sorted(set(tuple(p) for p in points))
    if len(p) < 3:
        return p
    def cross(o, a, b):
        return (a[0]-o[0])*(b[1]-o[1])-(a[1]-o[1])*(b[0]-o[0])
    def half(seq):
        result = []
        for x in seq:
            while len(result) >= 2 and cross(result[-2], result[-1], x) <= 0:
                result.pop()
            result.append(x)
        return result
    return half(p)[:-1] + half(reversed(p))[:-1]


def foot_x(frame, name, bl):
    x, y, yaw = frame['body']
    foot = frame['legs'][name]
    return ((foot[1]-x)*math.cos(yaw)+(foot[2]-y)*math.sin(yaw))/bl


def metrics(trace):
    dt, bl = trace['meta']['dt'], trace['meta']['bl']
    frames = [f for f in trace['frames'] if f['actual'] and f['tick'] <= trace['final']['alive']]
    rows = []
    for name in sorted(frames[0]['legs'] if frames else {}):
        touchdowns = []
        for i in range(1, len(frames)):
            if not frames[i-1]['legs'][name][0] and frames[i]['legs'][name][0]:
                touchdowns.append(i)
        cadence, duty, stance, swing, aep, pep, stroke = [], [], [], [], [], [], []
        for start, end in zip(touchdowns, touchdowns[1:]):
            span = frames[start:end]
            if not span or any(b['tick'] != a['tick']+1 for a,b in zip(span,span[1:])):
                continue
            period = (frames[end]['tick']-frames[start]['tick'])*dt
            if period <= 0:
                continue
            lift = next((i for i in range(start+1,end) if not frames[i]['legs'][name][0]), None)
            if lift is None:
                continue
            st = sum(f['legs'][name][0] for f in span)*dt
            cadence.append(1/period); duty.append(st/period); stance.append(st); swing.append(period-st)
            aep.append(foot_x(frames[start], name, bl)); pep.append(foot_x(frames[lift-1], name, bl))
            a,b=frames[start]['body'],frames[end]['body']
            stroke.append(math.hypot(b[0]-a[0], b[1]-a[1])/bl)
        rows.append(dict(leg=name, cycles=len(cadence), cadence_hz=mean(cadence), duty=mean(duty), stance_s=mean(stance), swing_s=mean(swing), aep_body_bl=mean(aep), pep_body_bl=mean(pep), cycle_displacement_bl=mean(stroke)))
    return rows


def load(trace_path, diag_path):
    trace = replay.parse(trace_path)
    with diag_path.open() as f:
        diag = list(csv.DictReader(f, delimiter='\t'))
    if len(diag) != len(trace['frames']):
        raise ValueError('diagnostic/trace length mismatch')
    for f, d in zip(trace['frames'], diag):
        if int(d['tick']) != f['tick'] or bool(int(d['actual'])) != f['actual']:
            raise ValueError('diagnostic/trace frame mismatch')
        f['support'] = {k: replay.finite(v) for k,v in d.items() if k not in ('tick','actual')}
        f['support']['hull'] = convex_hull([l[1:3] for l in f['legs'].values() if l[0]]) if f['actual'] else []
    return trace


def fmt(x):
    return '—' if x is None else f'{x:.4f}'


def render(output, entries):
    data = [dict(label=label, trace=load(t,d)) for label,t,d in entries]
    if len({(d['trace']['meta']['seed'],d['trace']['meta']['fraction'],d['trace']['meta']['dt']) for d in data}) != 1:
        raise ValueError('unpaired R5.1 traces')
    summary=[]
    for d in data:
        rows=metrics(d['trace'])
        margins=[f['support']['support_u'] for f in d['trace']['frames'] if f['actual'] and f['support']['support_u'] is not None]
        d['metrics']=rows
        summary.append((d['label'], rows, min(margins,default=None)))
    metric_path=output.with_suffix('.metrics.tsv')
    with metric_path.open('w') as file:
        columns=['mode','leg','cycles','cadence_hz','duty','stance_s','swing_s','aep_body_bl','pep_body_bl','cycle_displacement_bl','min_support_u']
        w=csv.DictWriter(file, fieldnames=columns,delimiter='\t');w.writeheader()
        for label,rows,margin in summary:
            for r in rows:w.writerow(dict(mode=label,min_support_u=margin,**r))
    page=replay.PAGE.replace('Auditoria anatômica R4','Auditoria anatômica R5.1').replace('Altura corporal neutra.', 'Altura e inclinação reais do modelo R5. O polígono verde representa os apoios efetivos; o ponto âmbar é o CM estimado.')
    page=page.replace('1000/60)', '1000*DATA[0].trace.meta.dt)')
    insertion="""if(f.actual&&f.support){const s=f.support,h=s.hull;for(let j=0;j<h.length;j++){const a=h[j],b=h[(j+1)%h.length];line([...a,0],[...b,0],'#2dd4bf',2,[4,3])}if(s.com_x!==null&&s.com_y!==null){let p=project([s.com_x,s.com_y,0]);ctx.fillStyle='#fbbf24';ctx.beginPath();ctx.arc(...p,5,0,Math.PI*2);ctx.fill()}$('s'+i).textContent+=`\\nApoio: ${fmt(s.support_u)} u | A: ${fmt(s.group_a_u)} u | B: ${fmt(s.group_b_u)} u\\nAltura ${fmt(s.z)} u | pitch ${fmt(s.pitch*180/Math.PI)}° | roll ${fmt(s.roll*180/Math.PI)}°\\n${fmt(s.actual_bl_s,3)} / ${fmt(s.command_bl_s,3)} BL/s`;}
"""
    anchor="let table='<table>"
    if page.count(anchor)!=1:raise ValueError('R4 renderer draw hook changed')
    page=page.replace(anchor,insertion+anchor)
    tables=[]
    for label,rows,margin in summary:
        tables.append(f'<h3>{html.escape(label)} · margem mínima {fmt(margin)} u</h3><table><tr><th>Pata</th><th>Ciclos</th><th>Hz</th><th>Duty</th><th>Stance s</th><th>Swing s</th><th>AEP BL</th><th>PEP BL</th><th>Ciclo BL</th></tr>')
        for r in rows:
            tables.append('<tr>'+''.join('<td>'+html.escape(str(v) if isinstance(v,(str,int)) else fmt(v))+'</td>' for v in r.values())+'</tr>')
        tables.append('</table>')
    panel='<section class="panel"><h2>Ciclos completos no prefixo válido</h2><p>AEP/PEP relativos ao centro do corpo; sem extrapolação de ciclos truncados. Margem mínima inclui frame terminal real.</p>'+''.join(tables)+f'<p><a href="{html.escape(metric_path.name)}">TSV das métricas</a></p></section>'
    page=page.replace('<div class="grid" id="panels"></div>', '<div class="grid" id="panels"></div>'+panel)
    output.write_text(page.replace('__DATA__',json.dumps(data,allow_nan=False,ensure_ascii=False,separators=(',',':')).replace('</','<\\/')),encoding='utf-8')


def main():
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);p.add_argument('baseline',type=Path);p.add_argument('baseline_diag',type=Path);p.add_argument('champion',type=Path);p.add_argument('champion_diag',type=Path);a=p.parse_args()
    render(a.output,[('Baseline',a.baseline,a.baseline_diag),('Campeão R5.1',a.champion,a.champion_diag)])


if __name__=='__main__':main()
