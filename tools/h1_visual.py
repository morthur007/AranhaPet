#!/usr/bin/env python3
"""Generate an offline top-view replay of committed spatial poses (10 Hz)."""
import argparse
import json
from pathlib import Path

HTML = '''<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<title>AranhaPet H1.5 – replay real</title>
<style>
body{font:15px system-ui;background:#12171e;color:#edf2f7;max-width:1100px;margin:20px auto;padding:0 16px}
canvas{width:100%;height:auto;background:#202a36;border:1px solid #526170;border-radius:8px}
.controls{display:flex;gap:12px;align-items:center;flex-wrap:wrap;margin:12px 0}input{flex:1;min-width:150px}
button,select{padding:7px;background:#29394a;color:white;border:1px solid #617388;border-radius:4px}
small{color:#b8c3d0}h1{font-size:24px}#info{font-variant-numeric:tabular-nums}
</style><h1>AranhaPet · H1.5 — replay de poses reais</h1>
<small>XY canônico, y para baixo. Amostras a 10 Hz, sem interpolação. Contorno corporal esquemático; segmentos das patas registrados pelo IK espacial. Solo não é uma grade física.</small>
<div class="controls"><label>Perfil <select id="profile"></select></label><button id="play">Pausar</button><input id="scrub" type="range" min="0" value="0"><span id="info"></span></div>
<canvas id="cv" width="960" height="720"></canvas>
<p><small>Verde: stance · azul: swing · laranja: formiga · amarelo: mosca pousada · cinza: mosca em voo · branco: boca · cruz: objetivo XY · tracejado: limite do centro.</small></p>
<script>
const datasets=__DATA__;const cv=document.querySelector('#cv'),c=cv.getContext('2d'),profile=document.querySelector('#profile'),scrub=document.querySelector('#scrub'),info=document.querySelector('#info'),play=document.querySelector('#play');
for(const key of Object.keys(datasets)){const o=document.createElement('option');o.value=key;o.textContent=key;profile.append(o)}
let i=0,running=true;const frames=()=>datasets[profile.value];
function draw(){const f=frames()[i];if(!f)return;const k=.4;c.clearRect(0,0,960,720);c.save();c.scale(k,k);
c.setLineDash([15,12]);c.strokeStyle='#74879b';c.lineWidth=3;c.strokeRect(280,280,1840,1240);c.setLineDash([]);
if(f.target){c.strokeStyle='#cbd5e1';c.lineWidth=4;const [x,y]=f.target;c.beginPath();c.moveTo(x-12,y);c.lineTo(x+12,y);c.moveTo(x,y-12);c.lineTo(x,y+12);c.stroke();}
for(const p of f.prey){c.fillStyle=p.kind==='Ant'?'#f59e0b':p.landed?'#fde047':'#94a3b8';c.beginPath();c.arc(p.xy[0],p.xy[1],p.size/2,0,Math.PI*2);c.fill();}
for(const l of f.legs){if(!l.points.length)continue;c.strokeStyle=l.stance?'#34d399':'#60a5fa';c.lineWidth=5;c.beginPath();l.points.forEach((p,j)=>j?c.lineTo(p[0],p[1]):c.moveTo(p[0],p[1]));c.stroke();const p=l.points.at(-1);c.fillStyle=c.strokeStyle;c.beginPath();c.arc(p[0],p[1],5,0,Math.PI*2);c.fill();}
const [x,y,a]=f.body;c.save();c.translate(x,y);c.rotate(a);c.fillStyle='#8797ad';c.beginPath();c.ellipse(-40,0,65,44,0,0,2*Math.PI);c.fill();c.fillStyle='#aebccd';c.beginPath();c.ellipse(45,0,55,37,0,0,2*Math.PI);c.fill();c.restore();
c.fillStyle='white';c.beginPath();c.arc(f.mouth[0],f.mouth[1],7,0,2*Math.PI);c.fill();c.restore();scrub.value=i;info.textContent=`${(f.tick/60).toFixed(1)} s | ${f.action}/${f.phase} | ${f.prey.length} presas`;}
function reset(){i=0;scrub.max=frames().length-1;draw()}profile.onchange=reset;scrub.oninput=()=>{i=Number(scrub.value);draw()};play.onclick=()=>{running=!running;play.textContent=running?'Pausar':'Reproduzir'};reset();setInterval(()=>{if(running){i=(i+1)%frames().length;draw()}},100);
</script></html>'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    datasets = {}
    for path in sorted(args.directory.glob('*-visual.jsonl')):
        frames = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
        if frames:
            for frame in frames:
                if len(frame['legs']) != 8 or any(len(leg['points']) != 8 for leg in frame['legs']):
                    raise ValueError(f"invalid committed joint data: {path}, tick {frame['tick']}")
            datasets[path.name.removesuffix('-visual.jsonl')] = frames
    if not datasets:
        raise SystemExit('no committed visual samples')
    data = json.dumps(datasets, separators=(',', ':'), allow_nan=False).replace('<', '\\u003c')
    dest = args.directory / 'replay.html'
    dest.write_text(HTML.replace('__DATA__', data), encoding='utf-8')
    print(dest)


if __name__ == '__main__':
    main()
