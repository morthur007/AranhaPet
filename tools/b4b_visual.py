#!/usr/bin/env python3
"""Run one directed Rust test and render committed 60 Hz poses, even on FAIL."""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile

FIELDS = ('tick action phase goal gate veto mode stopped launched landed x y z yaw speed pitch roll abdomen_pitch abdomen_yaw mouth_x mouth_y prey_x prey_y spent preparation stats rejection legs capture').split()
NUM = ('x y z yaw speed pitch roll abdomen_pitch abdomen_yaw mouth_x mouth_y prey_x prey_y spent').split()


def parse(log):
    rows = []
    for line in log.splitlines():
        if 'B4B_FRAME\t' not in line:
            continue
        values = line.split('B4B_FRAME\t', 1)[1].split('\t')
        if len(values) != len(FIELDS):
            raise ValueError(f'bad frame: expected {len(FIELDS)}, got {len(values)}')
        r = dict(zip(FIELDS, values))
        r['tick'] = int(r['tick'])
        for k in NUM:
            r[k] = float(r[k])
            if not math.isfinite(r[k]):
                raise ValueError(f'nonfinite {k} at {r["tick"]}')
        legs = []
        for item in filter(None, r['legs'].split(';')):
            name, stance, xyz = item.split(':', 2)
            points = [list(map(float, p.split(','))) for p in xyz.split('/') if p]
            if any(len(p) != 3 or not all(map(math.isfinite, p)) for p in points):
                raise ValueError('invalid leg points')
            legs.append(dict(name=name, stance=stance == 'true', points=points))
        r['legs'] = legs
        if rows and r['tick'] != rows[-1]['tick'] + 1:
            raise ValueError('nonsequential trace')
        rows.append(r)
    return rows


PAGE = r'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>B4b | Replay</title>
<style>body{margin:24px auto;max-width:1100px;padding:0 14px;background:#111827;color:#e5e7eb;font:15px system-ui}h1{font-size:24px}svg{width:100%;background:#1f2937;border-radius:10px}section{display:grid;grid-template-columns:2fr 1fr;gap:12px}button,input{margin:8px}input{width:65%}pre{white-space:pre-wrap;overflow-wrap:anywhere;background:#1f2937;padding:12px;border-radius:8px}small{color:#9ca3af} @media(max-width:700px){section{grid-template-columns:1fr}}</style>
<h1>B4b — Replay do teste dirigido</h1><p id="result"></p><p><small>Frames reais registrados a 60 Hz; linhas das patas vêm das articulações 3D. Marcador da mosca: estímulo roteirizado, não presa ecológica. Sem interpolação.</small></p>
<button id="prev">◀</button><button id="play">Play</button><button id="next">▶</button><input id="seek" type="range" min="0" value="0"><strong id="tick"></strong>
<section><div><h3>Vista superior (XY)</h3><svg id="xy" viewBox="0 0 700 390"></svg></div><div><h3>Vista lateral (XZ)</h3><svg id="xz" viewBox="0 0 350 390"></svg></div></section>
<h3>Velocidade, altura e desvio angular</h3><svg id="chart" viewBox="0 0 1000 250"></svg><p><small>Velocidade (u/s) em azul; altura relativa a 32 u em laranja; maior desvio angular (rad) em roxo, escala logarítmica. Faixa verde: PreparingHunt; faixa amarela: salto. Clique no gráfico para selecionar o tick.</small></p><pre id="detail"></pre><a href="test.log" style="color:#93c5fd">Log integral do teste</a>
<script>const rows=__DATA__, status=__STATUS__;let i=0,timer=null;const $=id=>document.getElementById(id);$('result').textContent=status+' | '+rows.length+' frames';$('seek').max=Math.max(0,rows.length-1);const esc=x=>String(x).replace(/[&<>\"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
function line(x,y,X,Y,color,w=1,dash=''){return `<line x1="${x}" y1="${y}" x2="${X}" y2="${Y}" stroke="${color}" stroke-width="${w}" ${dash?'stroke-dasharray="'+dash+'"':''}/>`}function dot(x,y,r,c){return `<circle cx="${x}" cy="${y}" r="${r}" fill="${c}"/>`}function label(x,y,s){return `<text x="${x}" y="${y}" font-size="11" fill="#e5e7eb">${esc(s)}</text>`}
function draw(){if(!rows.length){$('detail').textContent='Sem frames: verifique a compilação ou o log.';return}const r=rows[i];$('seek').value=i;$('tick').textContent=`tick ${r.tick} | ${(r.tick/60).toFixed(3)} s`;for(const [id,W,H,side] of [['xy',700,390,false],['xz',350,390,true]]){const pts=rows.flatMap(q=>[[q.x,q.y,q.z],[q.prey_x,q.prey_y,0],...q.legs.flatMap(l=>l.points)]);let minX=Math.min(...pts.map(p=>p[0]))-20,maxX=Math.max(...pts.map(p=>p[0]))+20;let minY=side?0:Math.min(...pts.map(p=>p[1]))-20,maxY=side?Math.max(45,...pts.map(p=>p[2]))+10:Math.max(...pts.map(p=>p[1]))+20;const scale=Math.min((W-30)/(maxX-minX),(H-45)/(maxY-minY));const X=x=>15+(x-minX)*scale,Y=y=>side?H-25-(y-minY)*scale:20+(y-minY)*scale;let svg=line(15,Y(side?0:700),W-15,Y(side?0:700),'#64748b',1,'5 4');for(const l of r.legs){const p=l.points;for(let k=1;k<p.length;k++)svg+=line(X(p[k-1][0]),Y(p[k-1][side?2:1]),X(p[k][0]),Y(p[k][side?2:1]),l.stance?'#2dd4bf':'#93c5fd',2);if(p.length){const t=p[p.length-1];svg+=dot(X(t[0]),Y(t[side?2:1]),3,l.stance?'#2dd4bf':'#93c5fd')}}const cy=side?r.z:r.y;svg+=dot(X(r.x),Y(cy),7,'#f8fafc')+dot(X(r.prey_x),Y(side?0:r.prey_y),5,'#f59e0b');if(!side)svg+=dot(X(r.mouth_x),Y(r.mouth_y),4,'#f472b6')+line(X(r.x),Y(r.y),X(r.mouth_x),Y(r.mouth_y),'#f472b6',2);svg+=label(15,15,side?'z = '+r.z.toFixed(6)+' u':'centro branco | boca rosa | mosca âmbar');$(id).innerHTML=svg;}
const w=1000,h=250,xx=j=>35+j*950/Math.max(1,rows.length-1), yy=v=>220-190*v;let chart='';rows.forEach((q,j)=>{if(q.gate==='PreparingHunt'||q.mode==='jump')chart+=`<rect x="${xx(j)}" y="25" width="${950/Math.max(1,rows.length-1)+1}" height="195" fill="${q.mode==='jump'?'#f59e0b':'#10b981'}" opacity=".15"/>`});let vmax=Math.max(1,...rows.map(q=>Math.abs(q.speed))),zmax=Math.max(1,...rows.map(q=>Math.abs(q.z-32)));for(const [fn,c] of [[q=>Math.abs(q.speed)/vmax,'#60a5fa'],[q=>Math.abs(q.z-32)/zmax,'#fb923c'],[q=>Math.max(0,Math.min(1,(Math.log10(Math.max(1e-10,Math.abs(q.pitch),Math.abs(q.roll),Math.abs(q.abdomen_pitch),Math.abs(q.abdomen_yaw)))+10)/10)),'#c084fc']])chart+=`<polyline fill="none" stroke="${c}" stroke-width="2" points="${rows.map((q,j)=>xx(j)+','+yy(fn(q))).join(' ')}"/>`;chart+=line(35,yy(.3),985,yy(.3),'#c084fc',1,'4 3')+label(40,yy(.3)-5,'1e-7 rad')+line(xx(i),20,xx(i),225,'#fff',1)+label(35,242,'tick '+rows[0].tick)+label(900,242,'tick '+rows.at(-1).tick);$('chart').innerHTML=chart;$('detail').textContent=Object.entries(r).filter(([k])=>k!=='legs').map(([k,v])=>k+': '+v).join('\n');}
$('seek').oninput=()=>{i=+$('seek').value;draw()};$('prev').onclick=()=>{i=Math.max(0,i-1);draw()};$('next').onclick=()=>{i=Math.min(rows.length-1,i+1);draw()};$('play').onclick=()=>{if(timer){clearInterval(timer);timer=null;$('play').textContent='Play';return}$('play').textContent='Pause';timer=setInterval(()=>{if(i>=rows.length-1){clearInterval(timer);timer=null;$('play').textContent='Play';return}i++;draw()},50)};$('chart').onclick=e=>{const b=$('chart').getBoundingClientRect();i=Math.max(0,Math.min(rows.length-1,Math.round(((e.clientX-b.left)/b.width*1000-35)/950*(rows.length-1))));draw()};draw();</script></html>'''


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--log', type=Path, help='render existing log instead of running cargo')
    a = p.parse_args()
    root = Path(__file__).resolve().parents[1]
    artifacts = root / 'artifacts'
    artifacts.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='b4b-visual-', dir=artifacts))
    log = out / 'test.log'
    if a.log:
        log.write_text(a.log.read_text(errors='replace'))
        rc = 0 if 'test result: ok.' in log.read_text() else 1
    else:
        with log.open('w') as f:
            rc = subprocess.run(['cargo', 'test', '--locked', '-p', 'spider-bridge', '--test', 'jump_behavior', 'moving_hunter_prepares_then_launches_and_captures', '--', '--nocapture', '--test-threads=1'], cwd=root, env={**os.environ, 'B4B_VISUAL': '1'}, stdout=f, stderr=subprocess.STDOUT, check=False).returncode
    text = log.read_text(errors='replace')
    rows = parse(text)
    with (out/'frames.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=FIELDS)
        writer.writeheader()
        for r in rows:
            writer.writerow({**r, 'legs': json.dumps(r['legs'])})
    status = 'PASS' if rc == 0 and rows else f'FAIL (exit {rc})'
    if not rows:
        rc = rc or 1
    # No raw HTML injection from log/JSON.
    (out/'replay.html').write_text(PAGE.replace('__DATA__', json.dumps(rows, ensure_ascii=False).replace('<', '\\u003c')).replace('__STATUS__', json.dumps(status)))
    print(f'{status}: {len(rows)} frames\nARTIFACTS={out}\nREPLAY={out / "replay.html"}')
    print('\n'.join(line for line in text.splitlines() if 'B4B_FRAME\t' not in line)[-3000:])
    return rc


if __name__ == '__main__':
    raise SystemExit(main())
