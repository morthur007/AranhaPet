#!/usr/bin/env python3
"""Measure accepted samples only, in body-relative XY, never the planar proxy.
A convex hull describes sampled workspace, not a swept-volume collision gate.
"""
import csv
import html
import math
import sys
from itertools import pairwise
from pathlib import Path

NAMES = tuple(f'{side}{i}' for side in 'LR' for i in range(1, 5))
COLORS = dict(zip(NAMES, ('#59cdb5', '#83a8ff', '#ffc66d', '#db9cfa',
                         '#39a98f', '#4d7ce3', '#ef9a42', '#c96cdd')))

def cross(a, b, c):
    return (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0])


def hull(points):
    points = sorted(set(points))
    if len(points) <= 2:
        return points
    def half(seq):
        stack = []
        for p in seq:
            while len(stack) > 1 and cross(stack[-2], stack[-1], p) <= 1e-12:
                stack.pop()
            stack.append(p)
        return stack
    return half(points)[:-1] + half(reversed(points))[:-1]


def area(poly):
    if len(poly) < 3:
        return 0.0
    return abs(sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(poly, poly[1:]+poly[:1])))/2


def intersection(subject, clip):
    if len(subject) < 3 or len(clip) < 3:
        return []
    for a,b in zip(clip, clip[1:]+clip[:1]):
        if not subject:
            break
        output=[]
        for p,q in zip(subject[-1:]+subject[:-1], subject):
            dp,dq=cross(a,b,p),cross(a,b,q)
            if (dp >= 0) != (dq >= 0):
                t=dp/(dp-dq)
                output.append((p[0]+t*(q[0]-p[0]),p[1]+t*(q[1]-p[1])))
            if dq >= 0:
                output.append(q)
        subject=output
    return subject


def span(angles):
    if not angles:
        return None
    unwrapped=[angles[0]]
    for a,b in pairwise(angles):
        unwrapped.append(unwrapped[-1]+math.atan2(math.sin(b-a),math.cos(b-a)))
    return math.degrees(max(unwrapped)-min(unwrapped))


def tsv(path, header, rows):
    with path.open('w', newline='') as stream:
        w=csv.writer(stream, delimiter='\t');w.writerow(header);w.writerows(rows)


def read_walk(path, length):
    # F: tick,status,phase,body x,y,heading,v,omega,...,intent,error.
    # L: name,stance,valid,target xyz,root xyz, optional eight joints xyz.
    data={name:[] for name in NAMES}
    frame=None
    with path.open() as stream:
        for line in stream:
            p=line.rstrip('\n').split('\t')
            if p[0]=='F':
                if p[2]!='ok':
                    break
                tick=int(p[1]);x,y,yaw,v=map(float,p[4:8])
                # Exclude startup neutral and recovery; requested Walk only.
                frame=(tick,x,y,math.cos(yaw),math.sin(yaw)) if v>1e-8 and p[13].startswith('Walk') else None
            elif p[0]=='L' and frame is not None and p[1] in data and p[3]=='1':
                tick,x,y,c,s=frame
                nums=list(map(float,p[4:]))
                if len(nums)!=30 or not all(map(math.isfinite,nums)):
                    continue
                def body(px,py):
                    dx,dy=px-x,py-y
                    return ((c*dx+s*dy)/length,(-s*dx+c*dy)/length)
                target=body(*nums[:2]);hip=body(*nums[3:5])
                joints=[body(*nums[i:i+2]) for i in range(6,30,3)]
                radius=math.dist(target,hip)
                theta=math.atan2(target[1]-hip[1],target[0]-hip[0])
                segment_angles=[math.atan2(b[1]-a[1],b[0]-a[0]) if math.dist(a,b)>1e-6 else None for a,b in pairwise(joints)]
                joint_angles=[math.atan2(math.sin(b-a),math.cos(b-a)) if a is not None and b is not None else None for a,b in pairwise(segment_angles)]
                data[p[1]].append((tick,p[2]=='1',target,radius,theta,joint_angles))
    return data


def measure(directory):
    length=None; bodies=[]
    for line in (directory/'rig.tsv').read_text().splitlines():
        p=line.split('\t')
        if p[0]=='M':length=float(p[2])
        elif p[0]=='B':bodies.append(tuple(map(float,p[2:8])))
    if length is None or length<=0:raise ValueError('missing body reference')
    data=read_walk(directory/'walk.tsv',length)
    workspaces={name:hull([r[2] for r in rows]) for name,rows in data.items()}
    measurements=[];events=[]
    for name,rows in data.items():
        if not rows:continue
        x=[r[2][0] for r in rows]; tuck=[]; swings=[]; start=None
        for a,b in pairwise(rows):
            if b[0]!=a[0]+1:start=None;continue
            if a[1] and not b[1]:start=b[0];events.append((name,b[0],'lift'))
            if not a[1] and b[1]:
                events.append((name,b[0],'touchdown'))
                if start is not None:
                    path=[r for r in rows if start<=r[0]<=b[0]]
                    if len(path)>1:
                        r0,r1=path[0][3],path[-1][3]; duration=path[-1][0]-path[0][0]
                        tuck.append(max((r0+(r1-r0)*(r[0]-start)/duration)-r[3] for r in path))
                        swings.append(path[-1][2][0]-path[0][2][0])
                start=None
        angles=[]
        for i in range(6):
            projected=[math.asin(min(1.0, abs(math.sin(r[5][i])))) for r in rows if r[5][i] is not None]
            angles.append(math.degrees(max(projected)-min(projected)) if projected else None)
        measurements.append([name,min(x),max(x),max(x)-min(x),span([r[4] for r in rows]),max(tuck,default=None),max(swings,default=None),len(tuck),*angles])
    overlaps=[]
    for side in 'LR':
        for i in range(1,4):
            a,b=f'{side}{i}',f'{side}{i+1}'
            ha,hb=workspaces[a],workspaces[b]; overlap=area(intersection(ha,hb)); union=area(ha)+area(hb)-overlap
            overlaps.append((a,b,overlap,overlap/union if union>1e-12 else None))
    tsv(directory/'walk-workspace.tsv',['leg','min_x_bl','max_x_bl','x_span_bl','root_foot_azimuth_span_deg','peak_radial_tuck_bl','max_swing_forward_bl','complete_swings',*[f'projected_noncollinearity_{i+1}_span_deg' for i in range(6)]],measurements)
    tsv(directory/'walk-phases.tsv',['leg','tick','event'],sorted(events,key=lambda r:(r[1],r[0])))
    tsv(directory/'walk-overlap.tsv',['leg_a','leg_b','hull_overlap_bl2','hull_iou'],overlaps)
    # A body-fixed view: horizontal = anatomical lateral, vertical = forward.
    # Envelopes are sampled hulls, not physical collision geometry.
    pts=[p for h in workspaces.values() for p in h];extent=max([.8]+[abs(v) for p in pts for v in p]);scale=250/extent
    def project(p):return (300+p[1]*scale,300-p[0]*scale)
    def coords(points):return ' '.join(f'{x:.2f},{y:.2f}' for x,y in map(project,points))
    parts=['<svg viewBox="0 0 600 600" width="100%" style="max-width:650px;background:#141c25">','<path d="M300 15V585M15 300H585" stroke="#455667"/>','<text x="300" y="18" text-anchor="middle" fill="white">Frente ↑</text>']
    for cx,cy,cz,rx,ry,rz in bodies:
        x,y=project((cx/length,cy/length));parts.append(f'<ellipse cx="{x:.2f}" cy="{y:.2f}" rx="{ry/length*scale:.2f}" ry="{rx/length*scale:.2f}" fill="#637182" opacity=".7"/>')
    for name,poly in workspaces.items():
        color=COLORS[name]
        if len(poly)>=3:parts.append(f'<polygon points="{coords(poly)}" fill="{color}" fill-opacity=".18" stroke="{color}" stroke-width="1.5"/>')
        if data[name]:
            parts.append(f'<polyline points="{coords([r[2] for r in data[name]])}" fill="none" stroke="{color}" stroke-opacity=".7"/>')
            x,y=project(max(poly,key=lambda p:p[0]));parts.append(f'<text x="{x:.2f}" y="{y:.2f}" fill="{color}">{name}</text>')
    parts.append('</svg>')
    ticks=[r[0] for rows in data.values() for r in rows];lo=min(ticks,default=0);hi=max(ticks,default=1);width=740/max(1,hi-lo+1)
    phase=['<svg viewBox="0 0 810 212" width="100%" style="background:#141c25">']
    for i,name in enumerate(NAMES):
        y=10+i*25;phase.append(f'<text x="8" y="{y+12}" fill="#e3eaf4">{name}</text>')
        for tick,stance,*_ in data[name]:
            x=55+(tick-lo)*width;color='#59cdb5' if stance else '#ffc66d';phase.append(f'<rect x="{x:.2f}" y="{y}" width="{width+.05:.2f}" height="15" fill="{color}"/>')
    phase.append('</svg>')
    title=html.escape(directory.name)
    html_doc=f'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>{title} — workspace</title><style>body{{font:15px system-ui;background:#10161e;color:#e8eef5;max-width:1000px;margin:24px auto;padding:0 16px}}a{{color:#91c9ff}}p{{color:#b4c1cc}}svg{{display:block;margin:16px 0}}table{{border-collapse:collapse}}td,th{{padding:5px;border-bottom:1px solid #40505c;text-align:right}}</style><h1>{title} — amplitude e coordenação</h1><p><a href="replay.html">Voltar ao replay</a> · <a href="walk-workspace.tsv">Métricas por pata</a> · <a href="walk-overlap.tsv">Interseções de envoltórias</a> · <a href="walk-phases.tsv">Eventos reais</a></p><p>Apenas frames aceitos com comando Walk e velocidade positiva. Sem extrapolação. Cada cor representa o espaço amostrado do tarso relativo ao corpo; a envoltória convexa pode incluir regiões não visitadas. Overlap não representa colisão física.</p>{''.join(parts)}<h2>Fases reais — ticks {lo}–{hi}</h2><p>Verde: apoio; âmbar: swing. Espaços vazios: amostra ausente.</p>{''.join(phase)}<p>A não colinearidade das juntas em XY mede a mudança do desenho visto de cima (0° para segmentos paralelos ou antiparalelos), não a flexão anatômica 3D. Recolhimento é o desvio positivo do raio raiz–tarso em relação à interpolação dos raios nos extremos do swing.</p></html>'''
    (directory/'workspace.html').write_text(html_doc,encoding='utf-8')
    print(f'{directory}: {len(ticks)} contact samples, {len(events)} phase events')


def main(root):
    directories=sorted({p.parent for p in root.rglob('walk.tsv') if (p.parent/'rig.tsv').exists()})
    errors=[]
    for directory in directories:
        try:measure(directory)
        except (OSError, ValueError, IndexError) as exc:errors.append(f'{directory}: {exc}')
    for error in errors:print(error,file=sys.stderr)
    if errors or not directories:return 1
    return 0


if __name__=='__main__':
    raise SystemExit(main(Path(sys.argv[1])))
