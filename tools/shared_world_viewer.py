#!/usr/bin/env python3
"""Build a portable top-down diagnostic replay in physical millimetres."""
import argparse
import json
import math
from pathlib import Path

TEMPLATE = r"""<!doctype html>
<html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>AranhaPet · Habitat compartilhado</title>
<style>
body{margin:0;color:#e5e7eb;background:#171b22;font:14px system-ui}
header,footer{padding:12px 18px;display:flex;align-items:center;gap:12px;flex-wrap:wrap}
header{background:#242a33}button,select{color:inherit;background:#374151;border:1px solid #68707e;padding:7px 12px;border-radius:5px}
input[type=range]{flex:1;min-width:140px}canvas{width:100%;height:min(75vh,850px);display:block;background:#e4e5e0}
#animals{display:flex;gap:24px;flex-wrap:wrap}#status{font-variant-numeric:tabular-nums}
</style>
<header><strong>AranhaPet · Mundo físico XY</strong><button id="play">Pausar</button>
<input id="seek" type="range" min="0" value="0"><select id="speed"><option value=".25">0,25×</option><option value=".5">0,5×</option><option value="1" selected>1×</option><option value="2">2×</option><option value="4">4×</option></select>
<label><input id="diagnostic" type="checkbox"> Diagnóstico</label><label>Foco <select id="focus"><option value="all">Habitat</option></select></label><label><input id="height" type="checkbox"> Realçar Z</label><span id="status"></span></header>
<canvas id="view"></canvas><footer id="animals"></footer>
<footer>Replay offline · coordenadas reais em mm · 60 amostras/s · Z representado por sombra e altura no diagnóstico. Sem skins.</footer>
<script id="data" type="application/json">__DATA__</script>
<script>
'use strict';
const data=JSON.parse(document.getElementById('data').textContent), $=id=>document.getElementById(id);
const canvas=$('view'), ctx=canvas.getContext('2d');
if(!data.length)throw Error('Replay vazio');
let cursor=0,playing=true,last=null,previous=-1;
$('seek').max=data.length-1;
$('play').onclick=()=>{if(cursor>=data.length-1)cursor=0;playing=!playing;$('play').textContent=playing?'Pausar':'Reproduzir';last=null};
$('seek').oninput=()=>{cursor=Number($('seek').value);playing=false;$('play').textContent='Reproduzir';last=null};
const names={phidippus_regius:'Phidippus',trochosa_ruricola:'Trochosa',maratus_volans:'Maratus',misumena_vatia:'Misumena'}, colors={phidippus_regius:'#314c62',trochosa_ruricola:'#75513b',maratus_volans:'#654b91',misumena_vatia:'#c6a63f'};
for(const a of data[0].animals){const o=document.createElement('option');o.value=String(a.id);o.textContent=`${names[a.species]} #${a.id} ${a.sex||''}`;$('focus').appendChild(o);}
const routineNames={None:'',Groom:'limpeza',Inspect:'inspeção',Shelter:'buscar repouso'};
const socialNames={None:'',Evade:'evadir',Threat:'defesa',Stalk:'espreitar',Ambush:'emboscar',Strike:'agarrar',Feed:'alimentar-se da aranha'};
const preyColors={ant:'#604030',fly:'#446d74',cricket:'#65783b',caterpillar:'#9e8131'};
const mix=(a,b,t)=>a+(b-a)*t, vec=(a,b,t)=>a.map((v,i)=>mix(v,b[i],t));
const angle=(a,b,t)=>a+Math.atan2(Math.sin(b-a),Math.cos(b-a))*t;
function interpolate(a,b,t){
  if(!b||t===0)return a;
  const insects=a.insects.map(p=>{const q=b.insects.find(x=>x.id===p.id);
    return q&&p.state===q.state?{...p,position:vec(p.position,q.position,t),heading:angle(p.heading,q.heading,t)}:p});
  const animals=a.animals.map((p,i)=>{const q=b.animals[i];return {...p,center:vec(p.center,q.center,t),yaw:angle(p.yaw,q.yaw,t),
    bodies:p.bodies.map((v,j)=>[vec(v[0],q.bodies[j][0],t),v[1]]),
    legs:p.legs.map((l,j)=>({stance:l.stance,joints:l.joints&&q.legs[j].joints?l.joints.map((v,k)=>vec(v,q.legs[j].joints[k],t)):l.joints}))}});
  return {...a,seconds:mix(a.seconds,b.seconds,t),insects,animals};
}
function draw(f){
  const dpr=Math.min(devicePixelRatio||1,2), w=Math.max(1,canvas.clientWidth*dpr),h=Math.max(1,canvas.clientHeight*dpr);
  if(canvas.width!==Math.round(w)||canvas.height!==Math.round(h)){canvas.width=Math.round(w);canvas.height=Math.round(h)}
  ctx.setTransform(1,0,0,1,0,0);ctx.clearRect(0,0,w,h);
  const focus=f.animals.find(a=>String(a.id)===$('focus').value);
  const span=focus?Math.max(28,focus.length*8):null;
  const scale=span?Math.min(w/span,h/(span*.78)):Math.min(w/(f.bounds[0]+8),h/(f.bounds[1]+8));
  const center=focus?focus.center:[0,0];
  const zproj=$('height').checked?.65:.12;
  ctx.setTransform(scale,0,0,scale,w/2-center[0]*scale,h/2-center[1]*scale);ctx.lineCap='round';ctx.lineJoin='round';
  ctx.fillStyle='#e4e5e0';ctx.fillRect(-f.bounds[0]/2,-f.bounds[1]/2,...f.bounds);
  ctx.strokeStyle='#858985';ctx.lineWidth=.3;ctx.strokeRect(-f.bounds[0]/2,-f.bounds[1]/2,...f.bounds);
  const diag=$('diagnostic').checked;
  if(diag){ctx.strokeStyle='#ced1ca';ctx.lineWidth=.1;for(let x=-f.bounds[0]/2;x<=f.bounds[0]/2;x+=10){ctx.beginPath();ctx.moveTo(x,-f.bounds[1]/2);ctx.lineTo(x,f.bounds[1]/2);ctx.stroke()}
  for(let y=-f.bounds[1]/2;y<=f.bounds[1]/2;y+=10){ctx.beginPath();ctx.moveTo(-f.bounds[0]/2,y);ctx.lineTo(f.bounds[0]/2,y);ctx.stroke()}}
  for(const [x,y,r,yellow] of (f.patches||[])){ctx.fillStyle=yellow?'#e8d88e':'#f8f8f0';ctx.beginPath();ctx.arc(x,y,r,0,2*Math.PI);ctx.fill();}
  for(const [x,y,x2,y2] of f.obstacles){ctx.fillStyle='#9a9b94';ctx.fillRect(x,y,x2-x,y2-y)}
  if(f.water){ctx.fillStyle=f.water[2]?'#559caf':'#a8b6b8';ctx.beginPath();ctx.ellipse(f.water[0],f.water[1],2.2,2.2,0,0,Math.PI*2);ctx.fill()}
  for(const p of f.insects){
    const [x,y,z]=p.position;ctx.fillStyle='rgba(0,0,0,.14)';ctx.beginPath();ctx.ellipse(x,y,p.radius,p.radius*.65,0,0,Math.PI*2);ctx.fill();
    ctx.save();ctx.translate(x,y-z*.18);ctx.rotate(p.heading);ctx.fillStyle=preyColors[p.kind]||'#555';ctx.beginPath();ctx.ellipse(0,0,p.radius*1.3,p.radius*.65,0,0,Math.PI*2);ctx.fill();ctx.restore();
    if(diag){ctx.fillStyle='#374151';ctx.font='1.8px system-ui';ctx.fillText(`${p.id} ${p.state} z=${z.toFixed(1)}`,x+1,y-1)}
  }
  for(const a of f.animals){
    if(a.carcassConsumed)continue;
    const color=a.species==='misumena_vatia'?`rgb(${Math.round(245-8*(a.pigment||0))},${Math.round(245-37*(a.pigment||0))},${Math.round(235-151*(a.pigment||0))})`:colors[a.species]||'#555';ctx.globalAlpha=a.dead?.4:1;
    if(diag && a.cue && a.social && a.social!=='None'){ctx.strokeStyle='#98612a';ctx.lineWidth=.25;ctx.setLineDash([1,1]);ctx.beginPath();ctx.moveTo(a.center[0],a.center[1]);ctx.lineTo(...a.cue.point);ctx.stroke();ctx.setLineDash([]);}
    for(const l of a.legs){
      if(!l.joints)continue;ctx.strokeStyle=diag?(l.stance?'#24734c':'#bf7d20'):color;ctx.lineWidth=.46;ctx.beginPath();
      for(let j=0;j<l.joints.length;j++){const p=l.joints[j],y=p[1]-p[2]*zproj;j?ctx.lineTo(p[0],y):ctx.moveTo(p[0],y)}ctx.stroke();
      if(diag){const p=l.joints.at(-1);ctx.fillStyle=ctx.strokeStyle;ctx.beginPath();ctx.arc(p[0],p[1],.3,0,Math.PI*2);ctx.fill()}
    }
    for(const [center,r] of a.bodies){ctx.fillStyle=color;ctx.beginPath();ctx.ellipse(center[0],center[1]-center[2]*zproj,r[0],r[1],a.yaw,0,Math.PI*2);ctx.fill()}
    if(diag && a.display>0){ctx.strokeStyle='#654b91';ctx.lineWidth=.3;ctx.beginPath();ctx.arc(a.center[0],a.center[1],a.length*.7,0,2*Math.PI);ctx.stroke();}
    if(diag){ctx.fillStyle='#333';ctx.font='2px system-ui';ctx.fillText(`${names[a.species]} #${a.id}${a.courtship!=null?' cortejo '+Math.round((a.display||0)*100)+'%':''}${a.species==='misumena_vatia'?' camo '+Math.round((a.camouflage||0)*100)+'%':''} ${socialNames[a.social]||routineNames[a.routine]||a.phase} · z=${a.center[2].toFixed(1)}`,a.center[0]+2,a.center[1]-2)}
    ctx.globalAlpha=1;
  }
  ctx.fillStyle='#555';ctx.font='2px system-ui';ctx.fillText('10 mm',-f.bounds[0]/2+3,f.bounds[1]/2-5);ctx.lineWidth=.4;ctx.beginPath();ctx.moveTo(-f.bounds[0]/2+3,f.bounds[1]/2-3);ctx.lineTo(-f.bounds[0]/2+13,f.bounds[1]/2-3);ctx.strokeStyle='#555';ctx.stroke();
}
function loop(now){
  if(last!==null&&playing)cursor=Math.min(data.length-1,cursor+Math.min(.25,Math.max(0,(now-last)/1000))*60*Number($('speed').value));
  last=now;
  if(cursor>=data.length-1&&playing){playing=false;$('play').textContent='Repetir'}
  const i=Math.floor(cursor), f=interpolate(data[i],data[i+1],cursor-i);
  draw(f);
  if(i!==previous){
    $('seek').value=i;
    $('status').textContent=`${f.seconds.toFixed(2)} s · ${f.insects.length} insetos · ${f.totals.consumed} refeições · ${f.totals.drinks} bebidas · ${f.totals.encounters??0} encontros · ${f.totals.peerBites??0} contatos ofensivos`;
    $('animals').textContent=f.animals.map(a=>`${names[a.species]} #${a.id}: ${a.dead?'morta':(socialNames[a.social]||routineNames[a.routine]||a.phase)} · fome ${(a.hunger*100).toFixed(0)}% · energia ${(a.energy*100).toFixed(0)}% · água ${(a.hydration*100).toFixed(0)}% · saúde ${(a.health*100).toFixed(0)}% · ${a.meals} insetos · ${a.peerMeals??0} presas aranhas · memória ${a.knownCells??0} células · risco ${((a.risk??0)*100).toFixed(0)}%`).join(' | ');
    previous=i;
  }
  requestAnimationFrame(loop);
}
requestAnimationFrame(loop);
</script></html>
"""
def load_trace(path):
    frames = []
    previous = None
    identity = None
    with path.open(encoding="utf-8") as source:
        for line in source:
            frame = json.loads(line)
            tick = frame["tick"]
            if previous is not None and tick - previous != 4:
                raise ValueError("shared replay must be sampled every four ticks")
            previous = tick
            if frame["bounds"] not in ([200, 140], [250, 175]) or not 1 <= len(frame["animals"]) <= 8:
                raise ValueError("invalid shared arena")
            current = [(a["id"], a["species"]) for a in frame["animals"]]
            if len({a[0] for a in current}) != len(current) or (identity is not None and current != identity):
                raise ValueError("animal identities changed during replay")
            identity = current
            for a in frame["animals"]:
                peer = a.get("socialPeer")
                if peer is not None and (peer == a["id"] or peer not in {x[0] for x in identity}):
                    raise ValueError("invalid social peer identity")
            ids = [p["id"] for p in frame["insects"]]
            if len(set(ids)) != len(ids):
                raise ValueError("duplicate prey ID")
            for animal in frame["animals"]:
                if len(animal["legs"]) != 8 or not all(math.isfinite(v) for v in animal["center"]):
                    raise ValueError("invalid anatomical pose")
            frames.append(frame)
    if not frames:
        raise ValueError("empty trace")
    return frames

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    frames = load_trace(args.trace)
    payload = json.dumps(frames, separators=(",", ":"), ensure_ascii=True, allow_nan=False)
    args.output.write_text(TEMPLATE.replace("__DATA__", payload.replace("</", "<\\/")), encoding="utf-8")

if __name__ == "__main__":
    main()
