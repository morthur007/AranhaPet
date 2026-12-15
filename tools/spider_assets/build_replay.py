#!/usr/bin/env python3
"""Build an offline browser replay of the actual native RGBA output."""
import argparse,csv,json
from pathlib import Path

HTML='''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>AranhaPet — replay texturizado</title>
<meta name="viewport" content="width=device-width,initial-scale=1"><style>
body{font:15px system-ui;background:#182027;color:#e8eef1;margin:24px}button,select,input{font:inherit}#viewport{overflow:auto;max-height:76vh;background:#101619;border:1px solid #52636d;margin:16px 0}#scene{position:relative;transform-origin:0 0}#scene img{position:absolute;pointer-events:none;image-rendering:auto}label{margin-right:12px}.controls{display:flex;gap:12px;align-items:center;flex-wrap:wrap}.controls input[type=range]{flex:1;min-width:160px}p{color:#b5c3cc}</style>
<h1>AranhaPet — saída nativa</h1><p>PNG RGBA produzidos pelo renderizador Rust, usando as poses reais da simulação. Posição no plano físico preservada.</p>
<div class="controls"><button id="play">Reproduzir</button><input id="frame" type="range" min="0" value="0"><span id="status"></span><label>Zoom <select id="zoom"><option value="1">1×</option><option value="2">2×</option><option value="4">4×</option></select></label><label>Fundo <select id="bg"><option value="#101619">Escuro</option><option value="#f2f2ee">Claro</option><option value="#868686">Cinza</option></select></label><label>Indivíduo <select id="animal"><option value="all">Todos</option></select></label></div>
<div id="viewport"><div id="scene"></div></div><p id="info"></p>
<script>const rows=__DATA__, scene=document.getElementById('scene'), slider=document.getElementById('frame'), zoom=document.getElementById('zoom'), animal=document.getElementById('animal');const byFrame=new Map(), imgs=new Map();for(const r of rows){if(!byFrame.has(r.frame))byFrame.set(r.frame,[]);byFrame.get(r.frame).push(r);if(!imgs.has(r.id)){let img=document.createElement('img');img.alt=r.species;scene.append(img);imgs.set(r.id,img);let opt=document.createElement('option');opt.value=r.id;opt.textContent=r.species;animal.append(opt);}}
const maxFrame=Math.max(...byFrame.keys());slider.max=maxFrame;let active=false,start=0,base=0;const minX=Math.min(...rows.map(r=>r.x)), minY=Math.min(...rows.map(r=>r.y)),maxX=Math.max(...rows.map(r=>r.x+r.width)),maxY=Math.max(...rows.map(r=>r.y+r.height));function draw(){const n=Number(slider.value),z=Number(zoom.value),selected=animal.value,fr=byFrame.get(n)||[];for(const img of imgs.values())img.style.display='none';const rs=fr.filter(r=>selected==='all'||String(r.id)===selected);let x=minX-12,y=minY-12,w=maxX-minX+24,h=maxY-minY+24;if(selected!=='all'&&rs.length){x=rs[0].x-12;y=rs[0].y-12;w=rs[0].width+24;h=rs[0].height+24;}scene.style.width=w*z+'px';scene.style.height=h*z+'px';for(const r of rs){const img=imgs.get(r.id);img.style.display='block';img.style.left=(r.x-x)*z+'px';img.style.top=(r.y-y)*z+'px';img.style.width=r.width*z+'px';img.style.height=r.height*z+'px';img.src=r.path;}document.getElementById('status').textContent=`${n}/${maxFrame} · ${(n/60).toFixed(2)} s`;document.getElementById('info').textContent=`Patas com IK inválido omitidas neste frame: ${rs.reduce((a,r)=>a+r.skipped_legs,0)}`;}
slider.oninput=()=>{base=Number(slider.value);start=performance.now();draw()};zoom.onchange=animal.onchange=draw;document.getElementById('bg').onchange=e=>document.getElementById('viewport').style.background=e.target.value;document.getElementById('play').onclick=e=>{active=!active;e.target.textContent=active?'Pausar':'Reproduzir';base=Number(slider.value);start=performance.now();if(active)requestAnimationFrame(loop)};function loop(t){if(!active)return;const next=(base+Math.floor((t-start)*60/1000))%(maxFrame+1);if(next!==Number(slider.value)){slider.value=next;draw()}requestAnimationFrame(loop)}draw();</script></html>'''

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('directory',type=Path);a=p.parse_args();rows=[]
    with (a.directory/'frames.tsv').open() as f:
        for r in csv.DictReader(f,delimiter='\t'):
            name=r['species'];assert name.replace('_','').isalnum();row={k:int(r[k]) for k in ('frame','id','x','y','width','height','skipped_legs')};row['species']=name;row['path']=f'{row["id"]}-{name}/{row["frame"]:06}.png';assert (a.directory/row['path']).is_file(),row['path'];rows.append(row)
    if not rows:raise ValueError('empty replay')
    (a.directory/'index.html').write_text(HTML.replace('__DATA__',json.dumps(rows,separators=(',',':'))),encoding='utf-8')
    print(a.directory/'index.html')
if __name__=='__main__':main()
