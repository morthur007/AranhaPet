#!/usr/bin/env python3
"""Offline replay of actual ES Env ticks; no simulated/reconstructed failed pose."""
import csv
import json
import math
import pathlib
import sys


def parse(path):
    frames = []
    pending = {}
    final = None
    meta = None
    for line in path.read_text().splitlines():
        k, *v = line.split('\t')
        if k == 'M':
            meta = dict(species=v[0], seed=v[1], fraction=float(v[2]), ticks=int(v[3]), bl=float(v[4]), dt=float(v[5]))
        elif k == 'A':
            pending = dict(group=v[1], action=[], early=None)
        elif k == 'R':
            pending['action'].append([v[0], *map(float, v[1:])])
        elif k == 'T':
            pending['early'] = float(v[0])
        elif k == 'F':
            f = dict(tick=int(v[0]), status=v[1], body=list(map(float, v[2:5])), speed=float(v[5]), omega=float(v[6]), command=list(map(float, v[7:9])), reach=float(v[9]), reward=float(v[10]), hash=v[11], actual=bool(int(v[12])), legs=[], hull=[], gaps=[], violations=[], **pending)
            if f['tick'] != len(frames):
                raise ValueError(f'{path}: noncontiguous ticks')
            frames.append(f)
            pending = {}
        elif k == 'L':
            frames[-1]['legs'].append([v[0], v[1], int(v[2]), *map(float,v[3:])])
        elif k == 'H':
            frames[-1]['hull'].append(list(map(float,v)))
        elif k == 'G':
            frames[-1]['gaps'].append([v[0],v[1],int(v[2]),int(v[3]),float(v[4])])
        elif k in ('V','E'):
            frames[-1]['violations'].append(' | '.join(v))
        elif k == 'X':
            frames[-1]['violations'].append(f'{v[0]} ({v[1]})')
        elif k == 'S':
            final = dict(alive=int(v[0]), ticks=int(v[1]), reward=float(v[2]), hash=v[3])
        else:
            raise ValueError(f'{path}: unknown record {k}')
    if not meta or not final or len(frames) != final['ticks']+1:
        raise ValueError(f'{path}: missing metadata/summary or truncated replay')
    if int(final['hash'], 16) != int(frames[-1]['hash']):
        raise ValueError(f'{path}: summary hash mismatch')
    for f in frames:
        if f['actual'] and len(f['legs']) != 8:
            raise ValueError(f'{path}: incomplete frame')
        if f['gaps']:
            f['min_gap'] = min(f['gaps'], key=lambda g: g[-1])
        else:
            f['min_gap'] = None
    # Invalid numerical states remain explicit nulls in JSON (not fabricated zeros).
    def finite(x):
        if isinstance(x,float) and not math.isfinite(x): return None
        if isinstance(x,list): return [finite(v) for v in x]
        if isinstance(x,dict): return {k:finite(v) for k,v in x.items()}
        return x
    return finite(dict(meta=meta, final=final, frames=frames))


PAGE = r'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AranhaPet | ES audit</title><style>
body{background:#111820;color:#e2e8f0;font:15px system-ui;margin:20px}h1{font-size:24px}select,button,input{font:inherit}button,select{background:#293845;color:white;border:1px solid #54687b;padding:8px;border-radius:5px}input[type=range]{width:100%}.pair{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:12px}.panel{background:#18232e;border:1px solid #354655;border-radius:8px;padding:12px}canvas{width:100%;background:#0b121a;border-radius:5px}pre{white-space:pre-wrap;font-size:12px;overflow:auto}small{color:#a6bbcd}table{border-collapse:collapse;width:100%;font-size:12px}td,th{padding:4px;border-bottom:1px solid #334454;text-align:right}td:first-child,th:first-child{text-align:left}.bad{color:#fca5a5}.good{color:#8ce0c8}a{color:#8ce0c8}
</style><h1>Auditoria de locomoção residual</h1><p><small>Projeção planar real do núcleo; não é auditoria 3D. Verde: apoio; azul: swing; vermelho: violação. Linhas tracejadas: alvo de swing. Cada painel segue seu próprio corpo, na mesma escala BL.</small></p><select id="episodes"></select> <button id="play">Play</button> <button id="fault">Primeira falha</button> <button id="prev">−1 tick</button> <button id="next">+1 tick</button> <label><input id="pause" type="checkbox" checked> Pausar em falha</label><p id="clock"></p><input id="slider" type="range" min="0" value="0"><div class="pair" id="panels"></div><script>
const DATA=__DATA__;
const $=id=>document.getElementById(id); const panels=$('panels'); let run=0,tick=0,timer=null;
DATA.forEach((d,i)=>{let o=document.createElement('option');o.value=i;o.textContent=`seed ${d.seed} | ${d.baseline.final.alive} → ${d.policy.final.alive} ticks`; $('episodes').append(o)});
for(const name of ['baseline','policy']){let p=document.createElement('div');p.className='panel';p.innerHTML=`<h2>${name==='baseline'?'Baseline':'Política'}</h2><canvas id="${name}" width="640" height="440"></canvas><pre id="${name}stats"></pre><div id="${name}legs"></div><pre id="${name}actions"></pre>`;panels.append(p)}
function fmt(x,n=2){return x==null?'—':Number(x).toFixed(n)}
function draw(name,entry){const f=entry.frames[Math.min(tick,entry.frames.length-1)], end=tick>f.tick, c=$(name), ctx=c.getContext('2d');ctx.clearRect(0,0,c.width,c.height); const sc=80/entry.meta.bl; const point=(x,y)=>[320+(x-f.body[0])*sc,220+(y-f.body[1])*sc];
function line(a,b,color,width=1,dash=[]){ctx.strokeStyle=color;ctx.lineWidth=width;ctx.setLineDash(dash);ctx.beginPath();ctx.moveTo(...point(...a));ctx.lineTo(...point(...b));ctx.stroke();ctx.setLineDash([])}
if(f.actual && f.body.every(Number.isFinite)){if(f.hull.length){ctx.fillStyle='#73c4a61d';ctx.beginPath();f.hull.forEach((p,i)=>i?ctx.lineTo(...point(...p)):ctx.moveTo(...point(...p)));ctx.closePath();ctx.fill();ctx.strokeStyle='#356c63';ctx.stroke()}
ctx.save();ctx.translate(320,220);ctx.rotate(f.body[2]);ctx.fillStyle='#657a89';ctx.beginPath();ctx.ellipse(-14,0,27,19,0,0,Math.PI*2);ctx.fill();ctx.beginPath();ctx.ellipse(16,0,16,12,0,0,Math.PI*2);ctx.fill();ctx.strokeStyle='#c4d6e0';ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(36,0);ctx.stroke();ctx.restore();
for(const l of f.legs){if(l.slice(3,11).some(v=>v==null))continue;let color=l[12]<8?'#f87171':l[2]?'#64d8b4':'#76b7fa';if(f.min_gap&&f.min_gap[4]<6&&f.min_gap.slice(0,2).includes(l[0]))color='#f87171';line(l.slice(3,5),l.slice(5,7),color,3);line(l.slice(5,7),l.slice(7,9),color,3);if(!l[2])line(l.slice(9,11),l.slice(13,15),'#8cb5d4',1,[5,4]);let p=point(...l.slice(9,11));ctx.fillStyle=color;ctx.beginPath();ctx.arc(...p,4,0,Math.PI*2);ctx.fill();ctx.font='12px sans-serif';ctx.fillText(l[0],p[0]+5,p[1]-4)}
}else{ctx.fillStyle='#fca5a5';ctx.font='16px sans-serif';ctx.fillText('Sem FrameReport: tick rejeitado pelo scheduler',35,220)}
const gap=f.min_gap;$(name+'stats').textContent=`tick ${f.tick}${end?' | episódio encerrado':''} | ${f.status}\nv ${fmt(f.speed)} / ${fmt(f.command[0])} u/s | ω ${fmt(f.omega,4)} / ${fmt(f.command[1],4)} rad/s\nreserva mínima ${fmt(f.reach)} u | folga planar ${gap?fmt(gap[4])+' u '+gap[0]+'/'+gap[1]+' segmentos '+gap[2]+'/'+gap[3]:'—'}\n${f.violations.join('\n')}\nhash ${f.hash}`;
$(name+'stats').className=f.status==='FAIL'?'bad':'good';let table='<table><tr><th>Pata</th><th>Grupo</th><th>Apoio</th><th>Reserva u</th><th>Swing %</th><th>Tempo s</th><th>Altura u</th></tr>';for(const l of f.legs)table+=`<tr><td>${l[0]}</td><td>${l[1]}</td><td>${l[2]?'sim':'não'}</td><td>${fmt(l[12])}</td><td>${fmt(l[17]*100,0)}</td><td>${fmt(l[15],3)}</td><td>${fmt(l[16])}</td></tr>`;$(name+'legs').innerHTML=table+'</table>';$(name+'actions').textContent=`Grupo candidato: ${f.group||'—'} | antecipar (saída): ${fmt(f.early,4)}\nResíduos solicitados: dx local, dy local (u), duração (s), altura (u)\n${(f.action||[]).map(a=>a[0]+' '+a.slice(1).map(x=>fmt(x,4)).join(' | ')).join('\n')}`;
}
function update(){const d=DATA[run];$('slider').max=Math.max(d.baseline.final.ticks,d.policy.final.ticks);tick=Math.max(0,Math.min(tick,+$('slider').max));$('slider').value=tick;$('clock').textContent=`Tick ${tick} | ${fmt(tick*d.baseline.meta.dt,3)} s | currículo ${d.baseline.meta.fraction*100}%`;draw('baseline',d.baseline);draw('policy',d.policy)}
function stop(){if(timer)clearInterval(timer);timer=null;$('play').textContent='Play'}
$('episodes').onchange=()=>{stop();run=+$('episodes').value;tick=0;update()};$('slider').oninput=()=>{stop();tick=+$('slider').value;update()};$('prev').onclick=()=>{stop();tick--;update()};$('next').onclick=()=>{stop();tick++;update()};$('fault').onclick=()=>{stop();const d=DATA[run];const failures=[d.baseline,d.policy].flatMap(e=>e.frames.filter(f=>f.status==='FAIL').map(f=>f.tick));tick=failures.length?Math.min(...failures):+ $('slider').max;update()};$('play').onclick=()=>{if(timer){stop();return} $('play').textContent='Pause';timer=setInterval(()=>{if(tick>=+$('slider').max){stop();return}tick++;update();if($('pause').checked&&['baseline','policy'].some(n=>DATA[run][n].frames[tick]?.status==='FAIL'))stop()},1000/60)};update();
</script></html>'''


def main():
    root = pathlib.Path(sys.argv[1])
    rows = list(csv.DictReader((root/'replays.tsv').open(), delimiter='\t'))
    if not rows: raise ValueError('no replays')
    # Individual HTML files keep the browser memory bounded for long episodes.
    links = []
    faults = []
    meta = None
    for row in rows:
        data = dict(seed=row['seed'], baseline=parse(root/row['baseline']), policy=parse(root/row['policy']))
        for mode in ('baseline','policy'):
            if data[mode]['meta']['seed'] != row['seed'] or data[mode]['final']['alive'] != int(row[mode+'_alive']):
                raise ValueError('index/replay mismatch')
        meta = data['baseline']['meta']
        for mode in ('baseline', 'policy'):
            final = data[mode]['frames'][-1]
            if final['status'] == 'FAIL':
                leg = min((l for l in final['legs'] if l[12] is not None), key=lambda l:l[12], default=None)
                gap = final['min_gap']
                faults.append([row['seed'], mode, final['tick'], final['actual'], final['command'][0], final['command'][1], final['reach'], leg[0] if leg else '', gap[4] if gap else '', '/'.join(gap[:2]) if gap else '', '/'.join(map(str,gap[2:4])) if gap else '', ' | '.join(final['violations'])])
        name = row['seed']+'.html'
        (root/name).write_text(PAGE.replace('__DATA__',json.dumps([data],ensure_ascii=False,allow_nan=False,separators=(',',':')).replace('</','<\\/')))
        links.append(f'<li><a href="{name}">seed {row["seed"]}</a> — {row["baseline_alive"]} → {row["policy_alive"]} ticks</li>')
    with (root/'faults.tsv').open('w', newline='') as f:
        w = csv.writer(f, delimiter='\t')
        w.writerow(['seed','mode','tick','actual_frame','v_cmd','omega_cmd','min_reach','limiting_leg','min_gap','limiting_pair','segments','violations'])
        w.writerows(faults)
    episodes = list(csv.DictReader((root/'episodes.tsv').open(), delimiter='\t')) if (root/'episodes.tsv').exists() else []
    if episodes:
        with (root/'scorecard.tsv').open('w', newline='') as f:
            w = csv.writer(f, delimiter='\t')
            w.writerow(['mode','episodes','survival','complete','mean_reward','leg_clearance','reach_reserve'])
            for mode in ('baseline','policy'):
                alive = [int(e[mode+'_alive']) for e in episodes]
                violations = [json.loads(e[mode+'_violations']) for e in episodes]
                w.writerow([mode,len(episodes),sum(alive)/(len(episodes)*meta['ticks']),sum(a==meta['ticks'] for a in alive),sum(float(e[mode+'_reward']) for e in episodes)/len(episodes),sum(v.get('leg_clearance',0) for v in violations),sum(v.get('reach_reserve',0) for v in violations)])
    (root/'index.html').write_text('<!doctype html><meta charset="utf-8"><title>ES audit</title><style>body{font:17px system-ui;max-width:800px;margin:40px auto;background:#111820;color:#e2e8f0}a{color:#8ce0c8}li{margin:12px}</style><h1>Replays pareados</h1><p>Seleção diagnóstica, não amostra representativa. Métricas completas em <a href="episodes.tsv">episodes.tsv</a>. <a href="scorecard.tsv">Scorecard</a> · <a href="faults.tsv">Falhas dos replays</a>.</p><ul>'+''.join(links)+'</ul>')
    print(f'{len(rows)} paired replays: {root / "index.html"}')

if __name__ == '__main__': main()
