#!/usr/bin/env python3
"""Render the actual spatial reconstruction, not the planar proxy segments."""
import csv
import html
import json
import math
import pathlib
import sys


def finite(v):
    x = float(v)
    return x if math.isfinite(x) else None


def parse(path):
    meta = final = None
    frames = []
    for line in path.read_text().splitlines():
        key, *v = line.split('\t')
        if key == 'M':
            meta = dict(species=v[0], seed=v[1], fraction=float(v[2]), ticks=int(v[3]), bl=float(v[4]), dt=float(v[5]))
        elif key == 'F':
            if int(v[0]) != len(frames):
                raise ValueError(f'{path}: nonconsecutive frames')
            frames.append(dict(tick=int(v[0]), actual=bool(int(v[1])), body=list(map(finite, v[2:5])), velocity=list(map(finite,v[5:7])), reach=finite(v[7]), gap=finite(v[8]), body_gap=finite(v[9]), legs={}, joints={}, closest=None, faults=[], details=[], deadline=[], action=[], status='', classification='', command=[]))
        elif key == 'L':
            frames[-1]['legs'][v[0]] = [int(v[1]), *map(finite,v[2:])]
        elif key == 'J':
            if len(v) != 25:
                raise ValueError(f'{path}: incorrect anatomical joint count')
            frames[-1]['joints'][v[0]] = [list(map(finite, v[i:i+3])) for i in range(1,25,3)]
        elif key == 'C':
            frames[-1]['closest'] = [v[0],int(v[1]),v[2],int(v[3]),finite(v[4])]
        elif key == 'V':
            frames[-1]['faults'].append(v[0])
        elif key == 'E':
            frames[-1]['details'].append(' '.join(v))
        elif key == 'D':
            frames[-1]['deadline'] = list(map(int,v))
        elif key == 'A':
            frames[-1]['action'] = list(map(finite,v))
        elif key == 'P':
            frames[-1]['classification'],frames[-1]['status'] = v[:2]
            frames[-1]['command'] = list(map(finite,v[2:]))
        elif key == 'S':
            final = dict(alive=int(v[0]), ticks=int(v[1]), hash=v[2], classification=v[3], extra=v[4])
        else:
            raise ValueError(f'{path}: unexpected {key}')
    if not meta or not final or final['ticks']+1 != len(frames):
        raise ValueError(f'{path}: incomplete spatial trace')
    for f in frames:
        if f['actual'] and len(f['legs']) != 8:
            raise ValueError(f'{path}: missing contact')
    return dict(meta=meta, final=final, frames=frames)


PAGE = r'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AranhaPet R4 | Anatomia 3D</title><style>
body{background:#101820;color:#e2e8f0;font:15px system-ui;margin:20px}h1{font-size:24px}button,select{background:#263743;border:1px solid #506575;color:white;padding:8px;border-radius:5px;font:inherit}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:12px}.panel{background:#17232d;padding:12px;border:1px solid #354655;border-radius:8px}canvas{width:100%;background:#0b121a;border-radius:5px}pre{white-space:pre-wrap;font-size:12px;max-height:210px;overflow:auto}input[type=range]{width:100%}table{border-collapse:collapse;width:100%;font-size:12px}td,th{padding:4px;border-bottom:1px solid #344556;text-align:right}td:first-child,th:first-child{text-align:left}.fail{color:#fca5a5}.muted{color:#a6bbcd}
</style><h1>Auditoria anatômica R4</h1><p class="muted">Sete segmentos por pata, reconstruídos dos contatos efetivamente registrados. Altura corporal neutra. Verde: apoio; azul: swing; vermelho: violação espacial; âmbar: proxy planar. A projeção 2D não determina colisão; consulte a folga medida entre cápsulas. Prazo de apoio em ticks (60 = horizonte de 1 s, não limite real).</p><button id="play">Play</button> <button id="prev">−1</button> <button id="next">+1</button> <button id="fault">Primeira falha</button> <label>Vista <select id="view"><option value="oblique">Oblíqua</option><option value="top">Superior</option><option value="side">Lateral</option></select></label> <label><input type="checkbox" id="pause" checked> Pausar em falha</label><p id="clock"></p><input type="range" id="tick" min="0" value="0"><div class="grid" id="panels"></div><script>
const DATA=__DATA__, $=x=>document.getElementById(x);let tick=0,timer=null;const max=Math.max(...DATA.map(d=>d.trace.final.ticks));$('tick').max=max;
for(let i=0;i<DATA.length;i++){let p=document.createElement('div');p.className='panel';p.innerHTML=`<h2>${DATA[i].label}</h2><canvas id="c${i}" width="680" height="450"></canvas><pre id="s${i}"></pre><div id="l${i}"></div><pre id="a${i}"></pre>`;$('panels').append(p)}
const fmt=(x,n=2)=>x==null?'—':Number(x).toFixed(n);
function draw(d,i){const f=d.trace.frames[Math.min(tick,d.trace.final.ticks)], c=$('c'+i),ctx=c.getContext('2d');ctx.clearRect(0,0,c.width,c.height);const view=$('view').value,scale=150/d.trace.meta.bl,co=Math.cos(f.body[2]||0),si=Math.sin(f.body[2]||0);const project=p=>{let dx=p[0]-f.body[0],dy=p[1]-f.body[1],x=co*dx+si*dy,y=-si*dx+co*dy,z=p[2];if(view==='top')return [340+x*scale,225+y*scale];if(view==='side')return [340+x*scale,350-z*scale];return [340+(x-.3*y)*scale,280+(.53*y-.9*z)*scale]};
function line(a,b,color,width=2,dash=[]){ctx.strokeStyle=color;ctx.lineWidth=width;ctx.setLineDash(dash);ctx.beginPath();ctx.moveTo(...project(a));ctx.lineTo(...project(b));ctx.stroke();ctx.setLineDash([])}
if(f.actual){const x=f.body[0],y=f.body[1];for(let g=-2;g<=2;g++){line([x-180,y+g*70,0],[x+180,y+g*70,0],'#30404d',1);line([x+g*70,y-180,0],[x+g*70,y+180,0],'#30404d',1)}
for(const [name,pts] of Object.entries(f.joints)){if(pts.flat().some(x=>x==null))continue;const l=f.legs[name],col=l[4]<8||l[5]<6||l[6]<=0?'#f87171':l[0]?'#64d8b4':'#76b7fa';for(let k=0;k<7;k++)line(pts[k],pts[k+1],col,3);if(f.closest&&f.closest[4]<6){let seg=name===f.closest[0]?f.closest[1]:name===f.closest[2]?f.closest[3]:null;if(seg!==null)line(pts[seg],pts[seg+1],'#ff5959',7)}let p=project(pts[7]);ctx.fillStyle=col;ctx.beginPath();ctx.arc(...p,4,0,Math.PI*2);ctx.fill();ctx.fillText(name,p[0]+5,p[1]-5)}
}else{ctx.fillStyle='#fca5a5';ctx.fillText('Sem FrameReport real neste tick',30,220)}
$('s'+i).textContent=`tick ${f.tick}${tick>f.tick?' | terminou':''}\n${f.classification} | ${f.status}\nv ${fmt(f.velocity[0])} / ${fmt(f.command[0])} u/s | ω ${fmt(f.velocity[1],4)} / ${fmt(f.command[1],4)} rad/s\nreserva ${fmt(f.reach)} | cápsulas ${fmt(f.gap)} | corpo ${fmt(f.body_gap)} u\n${f.closest?f.closest[0]+':'+f.closest[1]+' / '+f.closest[2]+':'+f.closest[3]+' = '+fmt(f.closest[4])+' u':''}\n${f.faults.join(', ')}\n${f.details.join('\n')}`;$('s'+i).className=f.faults.length?'fail':'';
let table='<table><tr><th>Pata</th><th>Estado</th><th>Altura</th><th>Alcance</th><th>Folga</th><th>Corpo</th><th>Prazo</th></tr>';Object.entries(f.legs).forEach(([n,l],j)=>table+=`<tr><td>${n}</td><td>${l[0]?'apoio':'swing'}</td><td>${fmt(l[3])}</td><td>${fmt(l[4])}</td><td>${fmt(l[5])}</td><td>${fmt(l[6])}</td><td>${f.deadline[j]??'—'}</td></tr>`);$('l'+i).innerHTML=table+'</table>';$('a'+i).textContent=f.action.length?'Ação normalizada (8×4 + 2): '+f.action.map(x=>fmt(x,3)).join(' | '):''}
function update(){tick=Math.max(0,Math.min(tick,max));$('tick').value=tick;$('clock').textContent=`Tick ${tick} | ${fmt(tick*DATA[0].trace.meta.dt,3)} s | currículo ${DATA[0].trace.meta.fraction*100}%`;DATA.forEach(draw)}function stop(){if(timer)clearInterval(timer);timer=null;$('play').textContent='Play'}function failure(f){return f&&(!f.actual||f.faults.length||f.status==='FAIL')}$('play').onclick=()=>{if(timer){stop();return}$('play').textContent='Pause';timer=setInterval(()=>{if(tick>=max){stop();return}tick++;update();if($('pause').checked&&DATA.some(d=>failure(d.trace.frames[tick])))stop()},1000/60)};$('prev').onclick=()=>{stop();tick--;update()};$('next').onclick=()=>{stop();tick++;update()};$('tick').oninput=()=>{stop();tick=+$('tick').value;update()};$('view').onchange=update;$('fault').onclick=()=>{stop();let all=DATA.flatMap(d=>d.trace.frames.filter(failure).map(f=>f.tick));tick=all.length?Math.min(...all):max;update()};update();
</script></html>'''


def render(path, entries):
    data = [dict(label=label, trace=parse(p)) for label, p in entries]
    if len({(d['trace']['meta']['seed'], d['trace']['meta']['fraction']) for d in data}) != 1:
        raise ValueError('unpaired spatial traces')
    path.write_text(PAGE.replace('__DATA__',json.dumps(data,ensure_ascii=False,allow_nan=False,separators=(',',':')).replace('</','<\\/')))


def main():
    root=pathlib.Path(sys.argv[1])
    rows=list(csv.DictReader((root/'spatial-summary.tsv').open(),delimiter='\t'))
    pairs={}
    for r in rows:
        path=root/r['trace']
        # file naming: folder/fraction + numeric seed + mode
        key=(path.parent, path.name.rsplit('-',1)[0])
        pairs.setdefault(key,[]).append((r['mode'],path))
    links=[]
    for (folder,seed),entries in sorted(pairs.items()):
        target=folder/f'{seed}.html'
        render(target,entries)
        links.append(f'<li><a href="{html.escape(str(target.relative_to(root)))}">{html.escape(str(target.relative_to(root)))}</a></li>')
    (root/'index.html').write_text('<!doctype html><meta charset="utf-8"><title>ES R4</title><h1>Auditoria anatômica das sequências congeladas</h1><p><a href="spatial-summary.tsv">Resumo espacial</a> · Proxy planar no tick final não prova que o prefixo do episódio passou.</p><ul>'+''.join(links)+'</ul>')
    print(f'{len(pairs)} replays: {root / "index.html"}')


if __name__=='__main__':
    main()
