#!/usr/bin/env python3
"""Stable, buffered playback of actual native PNGs; no generated locomotion."""
import argparse
import collections
import csv
import json
import math
from pathlib import Path

HTML = r'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AranhaPet · intervenção 4</title>
<style>body{font:15px system-ui;background:#182027;color:#e8eef1;margin:22px}button,select,input{font:inherit}#viewport{overflow:auto;max-height:76vh;background:#101619;border:1px solid #52636d;margin:16px 0}canvas{display:block}label{margin-right:8px}.controls{display:flex;gap:10px;align-items:center;flex-wrap:wrap}#frame{flex:1;min-width:120px}p{color:#b5c3cc}</style>
<h1>AranhaPet · animação real</h1><p>Quadros nativos RGBA, com câmera estável. Selecione um indivíduo para acompanhar o centro físico, sem centralizar pela caixa de contorno.</p>
<div class="controls"><button id="play">Reproduzir</button><button id="prev">−1</button><button id="next">+1</button><input id="frame" type="range" min="0" value="0"><span id="status"></span><label>Zoom <select id="zoom"><option>1</option><option>2</option><option>4</option></select></label><label>Velocidade <select id="rate"><option value="1">1×</option><option value="0.5">0,5×</option><option value="0.25">0,25×</option></select></label><label>Indivíduo <select id="animal"><option value="all">Todos</option></select></label><label>Fundo <select id="bg"><option value="#101619">Escuro</option><option value="#f2f2ee">Claro</option><option value="#868686">Cinza</option></select></label></div>
<div id="viewport"><canvas id="scene"></canvas></div><p id="info"></p>
<script>const data=__DATA__,byFrame=new Map(),byId=new Map();for(const r of data){if(!byFrame.has(r.frame))byFrame.set(r.frame,[]);byFrame.get(r.frame).push(r);if(!byId.has(r.id))byId.set(r.id,[]);byId.get(r.id).push(r);}
const $=id=>document.getElementById(id), canvas=$("scene"), ctx=canvas.getContext('2d'), slider=$("frame"), select=$("animal");for(const [id,rows] of byId){const opt=document.createElement('option');opt.value=id;opt.textContent=rows[0].species;select.append(opt);}const last=Math.max(...byFrame.keys());slider.max=last;
function bounds(rows,local){let x=Infinity,y=Infinity,r=-Infinity,b=-Infinity;for(const q of rows){const ax=local?q.body_x:0,ay=local?q.body_y:0;x=Math.min(x,q.x-ax);y=Math.min(y,q.y-ay);r=Math.max(r,q.x+q.width-ax);b=Math.max(b,q.y+q.height-ay);}return [Math.floor(x)-10,Math.floor(y)-10,Math.ceil(r)+10,Math.ceil(b)+10];}
const worldBounds=bounds(data,false),localBounds=new Map([...byId].map(([id,rows])=>[id,bounds(rows,true)]));let cache=new Map(),generation=0,active=false,busy=false,clock=0,current=0;
function getImage(path){if(!cache.has(path)){cache.set(path,new Promise((resolve,reject)=>{const im=new Image();im.onload=()=>resolve(im);im.onerror=()=>reject(Error('Não foi possível abrir '+path));im.src=path;}));}return cache.get(path);}
function selected(n){const id=select.value;return (byFrame.get(n)||[]).filter(r=>id==='all'||String(r.id)===id);}
function preload(n){const keep=new Set();for(let k=-2;k<=10;k++){const i=(n+k+last+1)%(last+1);for(const r of selected(i)){keep.add(r.path);getImage(r.path).catch(()=>{});}}for(const key of cache.keys())if(!keep.has(key))cache.delete(key);}
async function draw(n){const gen=++generation;const id=select.value,rows=selected(n);try{const images=await Promise.all(rows.map(r=>getImage(r.path)));if(gen!==generation)return;const z=Number($("zoom").value),b=id==='all'?worldBounds:localBounds.get(Number(id));const width=Math.max(1,Math.ceil((b[2]-b[0])*z)),height=Math.max(1,Math.ceil((b[3]-b[1])*z));if(width>8192||height>8192){$("info").textContent='Zoom demasiado grande para a arena; reduza o zoom ou selecione um indivíduo.';return;}if(canvas.width!==width)canvas.width=width;if(canvas.height!==height)canvas.height=height;ctx.fillStyle=$("bg").value;ctx.fillRect(0,0,width,height);ctx.imageSmoothingEnabled=true;ctx.imageSmoothingQuality='high';for(let i=0;i<rows.length;i++){const r=rows[i],ax=id==='all'?0:r.body_x,ay=id==='all'?0:r.body_y;ctx.drawImage(images[i],(r.x-ax-b[0])*z,(r.y-ay-b[1])*z,r.width*z,r.height*z);}current=n;slider.value=n;$("status").textContent=`${n}/${last} · ${(n/60).toFixed(2)} s`;$("info").textContent=rows.map(r=>`${r.species}: ${r.action} | display ${r.display.toFixed(2)} | IK omitido ${r.skipped_legs}`).join(' · ');preload(n);}catch(e){$("info").textContent=e.message;active=false;$("play").textContent='Reproduzir';}}
function seek(n){active=false;$("play").textContent='Reproduzir';draw(Math.max(0,Math.min(last,n)));}slider.oninput=()=>seek(Number(slider.value));$("prev").onclick=()=>seek(current-1);$("next").onclick=()=>seek(current+1);for(const id of ['animal','zoom','bg'])$(id).onchange=()=>draw(current);$("play").onclick=()=>{active=!active;$("play").textContent=active?'Pausar':'Reproduzir';clock=performance.now();};
async function loop(t){if(active&&!busy&&t-clock>=1000/(60*Number($("rate").value))){busy=true;await draw((current+1)%(last+1));clock=t;busy=false;}requestAnimationFrame(loop);}draw(0);requestAnimationFrame(loop);</script></html>'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    root = parser.parse_args().directory
    rows = []
    counts = collections.Counter()
    with (root / 'frames.tsv').open() as stream:
        for r in csv.DictReader(stream, delimiter='\t'):
            name = r['species']
            if not name.replace('_', '').isalnum(): raise ValueError('invalid species ID')
            row = {k: int(r[k]) for k in ('frame','id','x','y','width','height','skipped_legs')}
            row.update({k: float(r[k]) for k in ('body_x','body_y','display','signal')})
            if not all(math.isfinite(row[k]) for k in ('body_x','body_y','display','signal')): raise ValueError('nonfinite presentation telemetry')
            row.update(species=name, action=r['action'])
            row['path'] = f'{row["id"]}-{name}/{row["frame"]:06}.png'
            if not (root / row['path']).is_file(): raise FileNotFoundError(row['path'])
            counts[r['action']] += 1
            rows.append(row)
    if not rows: raise ValueError('empty replay')
    summary = dict(frames=max(r['frame'] for r in rows)+1, animal_frames=len(rows), action_frames=dict(counts), displayed_frames=sum(r['display']>0 for r in rows if r['species']=='maratus_volans_male'), skipped_legs=sum(r['skipped_legs'] for r in rows))
    (root/'summary.json').write_text(json.dumps(summary,indent=2)+'\n',encoding='utf-8')
    (root/'index.html').write_text(HTML.replace('__DATA__',json.dumps(rows,separators=(',',':')).replace('<','\\u003c')),encoding='utf-8')
    print(root/'index.html',summary)


if __name__ == '__main__': main()
