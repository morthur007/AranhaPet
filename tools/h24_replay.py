#!/usr/bin/env python3
"""Build offline per-species replays from H2.4 real sampled joint traces.
Never reconstruct absent IK geometry. Always emit pages, even on failed builds.
"""
import csv
import html
import json
import math
import sys
from pathlib import Path

SPECIES = ("phidippus_regius", "trochosa_ruricola", "latrodectus_occidentalis")
SCENARIOS = ("idle", "creep", "walk", "turn-cw", "turn-ccw")


def number(s):
    if s == "-":
        return None
    x = float(s)
    return x if math.isfinite(x) else None


def read_rig(path):
    rig = {"name": path.parent.name, "L": 164, "height": 0, "com": [0, 0], "bodies": [], "radii": {}}
    if not path.exists():
        return rig
    for line in path.read_text().splitlines():
        p = line.split("\t")
        if p[0] == "M":
            rig.update(name=p[1], L=float(p[2]), height=float(p[3]), com=list(map(float, p[4:6])))
        elif p[0] == "B":
            rig["bodies"].append({"name": p[1], "center": list(map(float, p[2:5])), "radii": list(map(float, p[5:8]))})
        elif p[0] == "R":
            rig["radii"][p[1]] = list(map(float, p[2:9]))
    return rig


def read_trace(path):
    trace = {"frames": [], "status": "NOT RUN", "reason": "No trace produced", "event": None, "speculative": False, "trigger": None}
    if not path.exists():
        return trace
    trace.update(status="INCOMPLETE", reason="Trace ended without a final status")
    frame = None
    for line in path.read_text(errors="replace").splitlines():
        p = line.split("\t")
        try:
            if p[0] == "F" and len(p) == 15:
                frame = {"tick": int(p[1]), "status": p[2], "phase": p[3], "body": [number(x) for x in p[4:9]],
                         "metrics": [number(x) for x in p[9:13]], "intent": p[13], "reason": p[14], "legs": [], "planar": {}, "gap": None, "spatial_gap": None, "gate_error": None, "anatomy": {}}
                trace["frames"].append(frame)
            elif p[0] == "L" and frame is not None and len(p) in (10, 34):
                xyz = [number(x) for x in p[10:]]
                frame["legs"].append({"name": p[1], "stance": p[2] == "1", "valid": p[3] == "1",
                                      "target": [number(x) for x in p[4:7]], "root": [number(x) for x in p[7:10]],
                                      "joints": [xyz[i:i+3] for i in range(0, len(xyz), 3)]})
            elif p[0] == "T" and frame is not None and len(p) == 4:
                frame["pose"] = [number(x) for x in p[1:4]]
            elif p[0] == "A" and frame is not None and len(p) == 4:
                frame["anatomy"][p[1]] = {"reach": number(p[2]), "extension": number(p[3])}
            elif p[0] == "H" and len(p) == 3 and p[1] in ("stop-tail", "swing-tail"):
                trace.update(speculative=True, trigger=int(p[2]), kind=p[1])
            elif p[0] == "P" and frame is not None and len(p) == 8:
                frame["planar"][p[1]] = [[number(p[i]), number(p[i+1]), 0] for i in (2, 4, 6)]
            elif p[0] == "G" and frame is not None and len(p) == 6:
                frame["gap"] = {"a": p[1], "i": int(p[2]), "b": p[3], "j": int(p[4]), "value": number(p[5])}
            elif p[0] == "C" and frame is not None and len(p) == 6:
                frame["spatial_gap"] = {"a": p[1], "i": int(p[2]), "b": p[3], "j": int(p[4]), "value": number(p[5])}
            elif p[0] == "Q" and frame is not None and len(p) >= 2:
                frame["gate_error"] = p[1]
            elif p[0] == "E" and len(p) >= 4:
                trace["event"] = {"tick": int(p[1]), "intent": p[2], "reason": p[3]}
            elif p[0] == "S" and len(p) >= 2:
                trace.update(status=p[1], reason=p[2] if len(p) > 2 else "")
        except (ValueError, IndexError) as exc:
            trace.update(status="INCOMPLETE", reason=f"Malformed trace record: {exc}")
            break
    # A crash during writing may leave a partial block. Keep it visible but
    # do not present it as an accepted pose.
    for f in trace["frames"]:
        if len(f["legs"]) != 8:
            f["status"] = "incomplete"
            f["reason"] += " | Incomplete frame block"
            trace.update(status="INCOMPLETE", reason="Incomplete frame block")
    return trace


def write_swing_metrics(directory, data):
    """Only complete swings from accepted execution; never count a preview."""
    frames = data["scenarios"]["walk"]["frames"]
    length = data["rig"]["L"]
    legs = {}
    for frame in frames:
        if frame["status"] != "ok":
            break
        for leg in frame["legs"]:
            name = leg["name"]
            point = leg["target"]
            if not leg["valid"] or not all(isinstance(v, (int, float)) and math.isfinite(v) for v in point):
                continue
            state = legs.setdefault(name, {"last": None, "path": None, "rows": []})
            if not leg["stance"]:
                if state["path"] is None and state["last"] is not None:
                    state["path"] = [state["last"]]
                if state["path"] is not None:
                    state["path"].append(point)
            elif state["path"] is not None:
                path = state["path"] + [point]
                a, b = path[0], path[-1]
                dx, dy = b[0] - a[0], b[1] - a[1]
                chord = math.hypot(dx, dy)
                arc = sum(math.hypot(q[0]-r[0], q[1]-r[1]) for q, r in zip(path, path[1:]))
                deviation = max(abs(dx*(q[1]-a[1])-dy*(q[0]-a[0]))/chord for q in path) if chord > 1e-9 else 0.0
                state["rows"].append((frame["tick"], chord/length, arc/length, deviation/length))
                state["path"] = None
            state["last"] = point
    with (directory / "walk-swing-curvature.tsv").open("w", newline="") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["leg", "touchdown_tick", "chord_bl", "xy_arc_bl", "max_lateral_bl"])
        for name, state in sorted(legs.items()):
            for row in state["rows"]:
                writer.writerow([name, *row])


PAGE = r'''<!doctype html><html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>H2.4 — replay</title>
<style>
:root{color-scheme:dark;--bg:#11151b;--panel:#1d232c;--muted:#aebac8;--ink:#e9eef6;--ok:#58d6a8;--err:#ff7777}*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:15px system-ui,sans-serif}main{max-width:1250px;margin:auto;padding:20px}h1{font-size:24px;margin:0 0 8px}p{color:var(--muted);margin:8px 0 15px}a{color:#91c9ff}.controls{display:flex;gap:8px;align-items:center;flex-wrap:wrap;padding:12px 0}button,select{border:1px solid #45515e;background:#202934;color:var(--ink);border-radius:6px;padding:8px}button:disabled{opacity:.45}label{display:flex;align-items:center;gap:6px}input[type=range]{width:100%;accent-color:var(--ok)}canvas{display:block;width:100%;height:clamp(380px,65vh,680px);background:#131a23;border:1px solid #36424f;border-radius:9px}.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(135px,1fr));gap:8px;margin-top:10px}.stats div{background:var(--panel);padding:10px;border-radius:7px;color:var(--muted);font-size:12px}.stats b{display:block;color:var(--ink);font-size:17px;margin-top:4px;font-variant-numeric:tabular-nums}#reason{white-space:pre-wrap;overflow-wrap:anywhere;border:1px solid #45515e;background:var(--panel);border-radius:7px;padding:12px;color:var(--muted)}.legend{display:flex;gap:15px;flex-wrap:wrap;color:var(--muted);font-size:13px;margin-top:9px}.ok{color:var(--ok)}.bad{color:var(--err)}#summary{white-space:pre-wrap;overflow-wrap:anywhere}
</style><main><a href="../index.html">← Comparar espécies</a><h1 id="title"></h1><p>Replay dos frames reais do IK. Amostragem: 60 Hz. Pose corporal registrada pelo motor experimental; diagnóstico, não certificação de produção.</p>
<div class="controls"><label>Cenário <select id="scenario"></select></label><button id="play">▶ Reproduzir</button><button id="prev">−1 tick</button><button id="next">+1 tick</button><button id="lastgood">Último válido</button><button id="failure">Ir à falha</button><button id="tail">Ver previsão de parada</button><button id="swing">Ver previsão do swing</button><label>Velocidade <select id="rate"><option value="0.25">0,25×</option><option value="0.5">0,5×</option><option value="1" selected>1×</option><option value="2">2×</option></select></label></div>
<div class="controls"><label>Vista <select id="view"><option value="top">Superior (3D — autoridade)</option><option value="planar">Planar (diagnóstico)</option><option value="iso">Oblíqua</option><option value="side">Lateral</option></select></label><label><input id="follow" type="checkbox" checked> Seguir corpo</label><label><input id="labels" type="checkbox" checked> Nomes das patas</label><label><input id="hull" type="checkbox" checked> Apoios / COM</label><label><input id="trails" type="checkbox" checked> Trajetória real</label><label>Pata <select id="trailleg"><option value="all">Todas</option><option>L1</option><option>L2</option><option>L3</option><option>L4</option><option>R1</option><option>R2</option><option>R3</option><option>R4</option></select></label><label>Zoom <select id="zoom"><option value="0.65">0,65×</option><option value="1" selected>1×</option><option value="1.5">1,5×</option><option value="2">2×</option></select></label></div>
<canvas id="canvas"></canvas><div class="legend"><span class="ok">● Stance / apoio</span><span style="color:#f1c16d">● Swing</span><span class="bad">● IK não admissível / par 3D em conflito</span><span>× alvo sem IK disponível</span><span style="color:#ffbf67">● Menor distância planar (referência histórica)</span><span style="color:#91c9ff">— Trajetória amostrada · - - corda após touchdown</span></div><input type="range" id="timeline" min="0" max="0" value="0"><div id="time"></div><div class="stats" id="stats"></div><p id="summary"></p><div id="reason"></div></main>
<script id="data" type="application/json">__DATA__</script><script>
'use strict';
const data=JSON.parse(document.getElementById('data').textContent), rig=data.rig, $=id=>document.getElementById(id), canvas=$('canvas'), ctx=canvas.getContext('2d');
$('title').textContent=rig.name+(data.stride_trial?' — '+data.stride_trial.split('\n')[0]:(data.trial?' — '+data.trial.split('\n')[0]:''));let trace,idx=0,playing=false,last=0,carry=0;const extentCache=new WeakMap();
for(const [name,t] of Object.entries(data.scenarios)){const o=document.createElement('option');o.value=name;o.textContent=name+' — '+t.status;$('scenario').append(o);}
const finite=p=>Array.isArray(p)&&p.length>=2&&p.every(x=>typeof x==='number'&&Number.isFinite(x));
const fmt=(v,d=3)=>Number.isFinite(v)?v.toFixed(d):'—';
function setPlay(v){playing=v;last=0;carry=0;$('play').textContent=v?'⏸ Pausar':'▶ Reproduzir';if(v)requestAnimationFrame(loop)}
function choose(){setPlay(false);const name=$('scenario').value;trace=data.scenarios[name];idx=0;$('timeline').max=Math.max(0,trace.frames.length-1);$('failure').disabled=!trace.event&&!trace.frames.some(f=>f.status!=='ok')&&trace.status==='PASS';$('lastgood').disabled=trace.speculative||!trace.frames.some(f=>f.status==='ok');$('tail').disabled=trace.speculative||!data.scenarios[name+'-stop-tail'];$('swing').disabled=trace.speculative||!data.scenarios[name+'-swing-tail'];if(trace.speculative)$('view').value='top';$('summary').textContent=(trace.speculative?'PREVISÃO ISOLADA — NÃO EXECUTADA. Pedido rejeitado no tick '+trace.trigger+(trace.kind==='swing-tail'?'. Continuação do swing à velocidade pedida.\n':'. Cauda Stop em clone.\n'):'Resultado do cenário: ')+trace.status+(trace.reason?' — '+trace.reason:'')+(trace.event?'\nSem novo frame no tick '+trace.event.tick+': '+trace.event.reason:'');$('summary').className=trace.status==='PASS'?'ok':'bad';draw()}
function loop(t){if(!playing)return;if(last){carry+=(t-last)*0.06*Number($('rate').value);const n=Math.floor(carry);if(n){carry-=n;idx=Math.min(idx+n,trace.frames.length-1);draw();if(idx>=trace.frames.length-1){setPlay(false);return;}}}last=t;requestAnimationFrame(loop)}
function go(i){setPlay(false);idx=Math.max(0,Math.min(i,trace.frames.length-1));draw()}
function hull(points){const p=[...points].sort((a,b)=>a[0]-b[0]||a[1]-b[1]);const cross=(o,a,b)=>(a[0]-o[0])*(b[1]-o[1])-(a[1]-o[1])*(b[0]-o[0]);let lo=[],hi=[];for(const q of p){while(lo.length>1&&cross(lo.at(-2),lo.at(-1),q)<=0)lo.pop();lo.push(q)}for(const q of [...p].reverse()){while(hi.length>1&&cross(hi.at(-2),hi.at(-1),q)<=0)hi.pop();hi.push(q)}return lo.slice(0,-1).concat(hi.slice(0,-1))}
function draw(){const dpr=window.devicePixelRatio||1,W=canvas.clientWidth,H=canvas.clientHeight;canvas.width=W*dpr;canvas.height=H*dpr;ctx.setTransform(dpr,0,0,dpr,0,0);ctx.clearRect(0,0,W,H);$('timeline').value=idx;const f=trace.frames[idx];$('stats').replaceChildren();$('time').textContent=f?`Tick ${f.tick} · ${(f.tick/60).toFixed(3)} s · frame ${idx+1}/${trace.frames.length}`:'Sem frames registrados';$('reason').textContent=f?(f.status==='ok'?(trace.speculative?'Frame hipotético — nunca executado':'Frame aceito'):`FRAME ${f.status.toUpperCase()}: ${f.reason}\nMétricas podem ser parciais em um frame rejeitado.`)+'\nComando: '+f.intent+(f.gate_error?'\nGate da previsão: '+f.gate_error:'')+(trace.event&&idx===trace.frames.length-1?'\nFalha seguinte: '+trace.event.reason:''):(data.setup_error||trace.reason);if(f&&Object.keys(f.anatomy||{}).length){$('reason').textContent+='\nAlcance por pata (u; IK inválido = diagnóstico): '+f.legs.map(l=>`${l.name}${l.stance?' apoio':' swing'}${l.valid?'':' [inválido]'}: ${fmt(f.anatomy[l.name]?.reach,3)} / ${fmt(Number.isFinite(f.anatomy[l.name]?.extension)?100*f.anatomy[l.name].extension:null,1)}%`).join(' · ')}$('reason').style.color=f&&f.status==='ok'&&!trace.event?'var(--muted)':'var(--err)';if(!f||!finite(f.body)){ctx.fillStyle='#aebac8';ctx.font='16px system-ui';ctx.fillText('Nenhuma postura disponível. Consulte o log do ensaio.',20,40);return}
const [x,y,yaw,v,omega]=f.body, [height,pitch,roll]=f.pose||[rig.height,0,0], view=$('view').value, follow=$('follow').checked, initial=trace.frames[0].body;const cx=follow?x:initial[0],cy=follow?y:initial[1];
let bounds=extentCache.get(trace);if(!bounds){let local=rig.L,fixed=rig.L;for(const q of trace.frames){if(!finite(q.body))continue;const [bx,by]=q.body;for(const l of q.legs){for(const p of [l.target,l.root,...l.joints])if(finite(p)){local=Math.max(local,Math.hypot(p[0]-bx,p[1]-by),Math.abs(p[2]));fixed=Math.max(fixed,Math.hypot(p[0]-initial[0],p[1]-initial[1]),Math.abs(p[2]));}}}bounds=[fixed,local];extentCache.set(trace,bounds)}const extent=bounds[Number(follow)];
const scale=Math.min(W,H)*.44/extent*Number($('zoom').value);let axisU,axisV;
if(view==='top'||view==='planar'){axisU=[1,0,0];axisV=[0,1,0]}else if(view==='side'){axisU=[1,0,0];axisV=[0,0,-1]}else{const a=Math.PI/4;axisU=[Math.cos(a),Math.sin(a),0];axisV=[-Math.sin(a)*.53,Math.cos(a)*.53,-.848]}
const dot=(a,b)=>a.reduce((s,k,i)=>s+k*b[i],0);const proj=p=>{const q=[p[0]-cx,p[1]-cy,p[2]-((view==='top'||view==='planar')?0:rig.height*.5)];return[W/2+scale*dot(q,axisU),H/2+scale*dot(q,axisV)]};const direction=p=>{const [a,b,c]=p,sr=Math.sin(roll),cr=Math.cos(roll),sp=Math.sin(pitch),cp=Math.cos(pitch),sy=Math.sin(yaw),cyaw=Math.cos(yaw),q=[a,cr*b-sr*c,sr*b+cr*c],r=[cp*q[0]+sp*q[2],q[1],-sp*q[0]+cp*q[2]];return[cyaw*r[0]-sy*r[1],sy*r[0]+cyaw*r[1],r[2]]};const rot=p=>{const q=direction(p);return[x+q[0],y+q[1],height+q[2]]};
function line(a,b,color,width=1,dash=[]){if(!finite(a)||!finite(b))return;const p=proj(a),q=proj(b);ctx.strokeStyle=color;ctx.lineWidth=width;ctx.setLineDash(dash);ctx.beginPath();ctx.moveTo(...p);ctx.lineTo(...q);ctx.stroke();ctx.setLineDash([])}
function point(p,color,r=3){if(!finite(p))return;const q=proj(p);ctx.fillStyle=color;ctx.beginPath();ctx.arc(...q,r,0,Math.PI*2);ctx.fill()}
// Body ellipsoids projected using the covariance of their rotated axes.
function ellipse(b){const p=proj(rot(b.center)),a=[[b.radii[0],0,0],[0,b.radii[1],0],[0,0,b.radii[2]]].map(direction);const u=a.map(t=>dot(t,axisU)*scale),w=a.map(t=>dot(t,axisV)*scale);const A=dot(u,u),B=dot(u,w),C=dot(w,w),disc=Math.hypot(A-C,2*B),r1=Math.sqrt(Math.max(0,(A+C+disc)/2)),r2=Math.sqrt(Math.max(0,(A+C-disc)/2)),angle=.5*Math.atan2(2*B,A-C);ctx.beginPath();ctx.ellipse(...p,r1,r2,angle,0,Math.PI*2);ctx.fillStyle=b.name==='prosoma'?'#556477':'#887564';ctx.fill();ctx.strokeStyle='#bfccdb';ctx.lineWidth=1;ctx.stroke()}
// Ground grid, 1 BL. A body-fixed camera does not alter recorded coordinates.
const g=rig.L;for(let i=-6;i<=6;i++){const gx=Math.floor(cx/g)*g+i*g,gy=Math.floor(cy/g)*g+i*g;line([gx,cy-g*6,0],[gx,cy+g*6,0],'#26323f');line([cx-g*6,gy,0],[cx+g*6,gy,0],'#26323f')}
if($('hull').checked){const pts=hull(f.legs.filter(l=>l.stance&&finite(l.target)).map(l=>[l.target[0],l.target[1],0]));if(pts.length>=3){ctx.beginPath();for(let i=0;i<pts.length;i++){const q=proj(pts[i]);if(i)ctx.lineTo(...q);else ctx.moveTo(...q)}ctx.closePath();ctx.fillStyle='#56d6aa19';ctx.fill();ctx.strokeStyle='#56d6aa66';ctx.stroke()}const com3=rot([...rig.com,0]);const c=[com3[0],com3[1],0];point(c,'#fff',4)}
// Trace the current (or most recent completed) swing using the actual
// recorded target positions. Do not extrapolate missing or future samples.
if($('trails').checked&&view!=='planar'){
 for(const leg of f.legs){
  if($('trailleg').value!=='all'&&$('trailleg').value!==leg.name)continue;
  const at=i=>trace.frames[i]?.legs.find(l=>l.name===leg.name);
  let end=idx, completed=leg.stance;
  if(completed){while(end>0&&idx-end<180&&at(end-1)?.stance)end--;if(end===0||at(end-1)?.stance!==false)continue;}
  let start=end;
  if(completed)start--;
  while(start>0&&end-start<180&&at(start)?.stance===false)start--;
  if(at(start)?.stance!==true)continue;
  const pts=[];for(let i=start;i<=end;i++){const l=at(i);if(!l||!finite(l.target))break;pts.push(l.target)}
  if(pts.length<2)continue;
  for(let i=1;i<pts.length;i++)line(pts[i-1],pts[i],'#91c9ff',2);
  if(completed){line(pts[0],pts.at(-1),'#d8e5ef',1,[3,4]);point(pts[0],'#91c9ff',3);point(pts.at(-1),'#91c9ff',3)}
 }
}
if(view!=='planar')for(const l of f.legs){const color=!l.valid?'#ff7777':l.stance?'#58d6a8':'#f1c16d',radii=rig.radii[l.name]||[];if(l.joints.length===8&&l.joints.every(finite)){for(let j=0;j<7;j++){line(l.joints[j],l.joints[j+1],color,Math.max(1.3,(radii[j]||1)*scale*2),l.valid?[]:[5,4]);point(l.joints[j],color,2)}}else{line(l.root,l.target,color,1.5,[5,5]);if(finite(l.target)){const p=proj(l.target);ctx.strokeStyle=color;ctx.beginPath();ctx.moveTo(p[0]-5,p[1]-5);ctx.lineTo(p[0]+5,p[1]+5);ctx.moveTo(p[0]-5,p[1]+5);ctx.lineTo(p[0]+5,p[1]-5);ctx.stroke()}}point(l.target,color,4);if($('labels').checked&&finite(l.target)){const p=proj(l.target);ctx.font='12px system-ui';ctx.fillStyle=color;ctx.fillText(l.name,p[0]+6,p[1]-6)}}
// Only highlight the actual closest 3D capsule pair when it violates
// the unchanged reference screening limit. The red border alone marks
// rejected requests (including otherwise valid frames with a bad future).
if(view!=='planar'&&f.spatial_gap&&Number.isFinite(f.spatial_gap.value)){
 const gap=f.spatial_gap,a=f.legs.find(l=>l.name===gap.a),b=f.legs.find(l=>l.name===gap.b);
 if(gap.value<6&&a?.valid&&b?.valid&&a.joints.length===8&&b.joints.length===8){
  line(a.joints[gap.i],a.joints[gap.i+1],'#ff7777',Math.max(5,2*(rig.radii[a.name]?.[gap.i]||1)*scale));
  line(b.joints[gap.j],b.joints[gap.j+1],'#ff7777',Math.max(5,2*(rig.radii[b.name]?.[gap.j]||1)*scale));
 }
}
for(const b of [...rig.bodies].reverse())ellipse(b);line(rot([0,0,0]),rot([rig.L*.28,0,0]),'#e8eef8',2);point(rot([0,0,0]),'#e8eef8',3);
if(view==='planar'){
 const chains=f.planar||{}, gap=f.gap;
 if(Object.keys(chains).length===0){ctx.fillStyle='#aebac8';ctx.font='14px system-ui';ctx.fillText('Traçado planar não registrado neste artifact.',20,35)}
 for(const l of f.legs){const p=chains[l.name];if(!p||!p.every(finite))continue;const color=l.stance?'#58d6a8':'#f1c16d';for(let j=0;j<2;j++){line(p[j],p[j+1],color,2);point(p[j],color,3)}point(p[2],color,4);if($('labels').checked){const q=proj(p[2]);ctx.fillStyle=color;ctx.font='12px system-ui';ctx.fillText(l.name,q[0]+6,q[1]-6)}}
 if(gap&&Number.isFinite(gap.value)){
  const a=chains[gap.a],b=chains[gap.b],color='#ffbf67';
  if(a&&b&&a[gap.i]&&a[gap.i+1]&&b[gap.j]&&b[gap.j+1]){line(a[gap.i],a[gap.i+1],color,5);line(b[gap.j],b[gap.j+1],color,5);}
  ctx.fillStyle=color;ctx.font='bold 14px system-ui';ctx.fillText(`${gap.a}[${gap.i+1}]/${gap.b}[${gap.j+1}] — ${fmt(gap.value,6)} u (referência 8 u; sem veto)`,20,35);
 }
}
if(view!=='planar'&&f.spatial_gap&&Number.isFinite(f.spatial_gap.value)){
 const gap=f.spatial_gap;ctx.fillStyle=gap.value<6?'#ff7777':'#58d6a8';ctx.font='bold 14px system-ui';
 ctx.fillText(`3D ${gap.a}[${gap.i+1}]/${gap.b}[${gap.j+1}] — ${fmt(gap.value,6)} u (mín. 6 u)`,20,35);
}
if(trace.speculative){ctx.fillStyle='#ffbf67' ;ctx.font='bold 13px system-ui';ctx.fillText(`PREVISÃO NÃO EXECUTADA · +${f.tick-trace.trigger} ticks`,20,56)}
ctx.fillStyle='#e8eef8';ctx.font='13px system-ui';ctx.fillText(`1 BL = ${rig.L} u`,20,H-25);ctx.strokeStyle='#e8eef8';ctx.lineWidth=2;ctx.beginPath();ctx.moveTo(20,H-15);ctx.lineTo(20+g*scale,H-15);ctx.stroke();if(f.status!=='ok'){ctx.strokeStyle='#ff7777';ctx.lineWidth=4;ctx.strokeRect(2,2,W-4,H-4)}
const names=['Velocidade (BL/s)','Giro (rad/s)','Reserva de alcance (u)','Folga cápsulas (u)','Folga corpo (u)','Margem apoio (u)','Patas apoiadas','Fase motor','Menor folga planar (diagnóstico)','Par planar','Par cápsulas 3D','L4: alcance (u)','L4: extensão (%)','Menor alcance em apoio (u)','Altura (u)','Pitch (°)','Roll (°)'];const values=[fmt(v/rig.L),fmt(omega),...f.metrics.map(t=>fmt(t)),f.legs.filter(l=>l.stance).length,f.phase,fmt(f.gap?.value,6),f.gap?`${f.gap.a}/${f.gap.b}`:'—',f.spatial_gap?`${f.spatial_gap.a}[${f.spatial_gap.i+1}]/${f.spatial_gap.b}[${f.spatial_gap.j+1}]`:'—',fmt(f.anatomy?.L4?.reach,6),fmt(Number.isFinite(f.anatomy?.L4?.extension)?100*f.anatomy.L4.extension:null,2),fmt(Math.min(...f.legs.filter(l=>l.stance&&Number.isFinite(f.anatomy?.[l.name]?.reach)).map(l=>f.anatomy[l.name].reach)),6),fmt(height,4),fmt(pitch*180/Math.PI,3),fmt(roll*180/Math.PI,3)];for(let i=0;i<names.length;i++){const el=document.createElement('div'),b=document.createElement('b');el.textContent=names[i];b.textContent=values[i];el.append(b);$('stats').append(el)}
}
$('scenario').onchange=choose;$('play').onclick=()=>{if(playing)setPlay(false);else if(trace.frames.length){if(idx===trace.frames.length-1)idx=0;setPlay(true)}};$('timeline').oninput=e=>go(Number(e.target.value));$('prev').onclick=()=>go(idx-1);$('next').onclick=()=>go(idx+1);$('failure').onclick=()=>{const n=trace.frames.findIndex(f=>f.status!=='ok'||f.gate_error);go(n<0?trace.frames.length-1:n)};$('tail').onclick=()=>{$('scenario').value+='-stop-tail';choose()};$('swing').onclick=()=>{$('scenario').value+='-swing-tail';choose()};$('lastgood').onclick=()=>go(trace.frames.findLastIndex(f=>f.status==='ok'));for(const id of ['view','follow','labels','hull','zoom','trails','trailleg'])$(id).onchange=draw;window.addEventListener('resize',draw);$('scenario').value='walk';choose();
</script></html>'''


def render_replay(directory, errors, back="../index.html", hz=60):
    if hz not in (60, 120, 240):
        raise ValueError("unsupported replay clock")
    directory.mkdir(parents=True, exist_ok=True)
    try:
        rig = read_rig(directory / "rig.tsv")
    except (ValueError, IndexError) as exc:
        errors.append(f"{directory.name}: malformed rig: {exc}")
        rig = read_rig(directory / "nonexistent-rig.tsv")
    setup = directory / "setup-error.txt"
    trial = directory / "gait-trial.txt"
    stride = directory / "stride-trial.txt"
    data = {"rig": rig, "scenarios": {s: read_trace(directory / f"{s}.tsv") for s in SCENARIOS},
            "setup_error": setup.read_text(errors="replace") if setup.exists() else "",
            "trial": trial.read_text(errors="replace") if trial.exists() else "",
            "stride_trial": stride.read_text(errors="replace") if stride.exists() else ""}
    for scenario in SCENARIOS:
        for kind in ("stop-tail", "swing-tail"):
            tail = directory / f"{scenario}-{kind}.tsv"
            if tail.exists() and tail.stat().st_size:
                preview = read_trace(tail)
                preview.update(speculative=True, kind=kind)
                data["scenarios"][scenario + "-" + kind] = preview
    if stride.exists():
        write_swing_metrics(directory, data)
    payload = json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).replace("<", "\\u003c")
    page = PAGE.replace('href="../index.html"', f'href="{back}"', 1)
    page = page.replace("Amostragem: 60 Hz", f"Amostragem: {hz} Hz")
    page = page.replace("(f.tick/60)", f"(f.tick/{hz})")
    page = page.replace("(t-last)*0.06", f"(t-last)*{hz / 1000}")
    if stride.exists():
        links = '<p><a href="walk-swing-curvature.tsv">Trajetórias completas: corda, arco e curvatura (TSV)</a>'
        if (directory / "walk-strides.tsv").exists():
            links += ' · <a href="walk-strides.tsv">Passadas e cadência por pata (TSV)</a>'
        if (directory / "workspace.html").exists():
            links += ' · <a href="workspace.html">Amplitude, fases e workspaces</a>'
        page = page.replace('<canvas id="canvas">', links + '</p><canvas id="canvas">', 1)
    (directory / "replay.html").write_text(page.replace("__DATA__", payload), encoding="utf-8")
    return rig, data


def generate(root):
    rows = []
    errors = []
    style = '<style>body{font:16px system-ui;margin:35px;background:#131a23;color:#e9eef6}a{color:#91c9ff}td,th{padding:12px;text-align:left;border-bottom:1px solid #45515e}table{border-collapse:collapse}</style>'
    for name in SPECIES:
        rig, data = render_replay(root / name, errors)
        cells = ''.join(f'<td>{html.escape(data["scenarios"][s]["status"])}</td>' for s in SCENARIOS)
        rows.append(f'<tr><td><a href="{name}/replay.html">{html.escape(rig["name"])}</a></td>{cells}</tr>')
    calibration = root / SPECIES[0] / "calibration"
    extra = ""
    if calibration.is_dir():
        trials = []
        for directory in sorted(p for p in calibration.iterdir() if p.is_dir()):
            _, data = render_replay(directory, errors)
            cells = ''.join(f'<td>{html.escape(data["scenarios"][s]["status"])}</td>' for s in SCENARIOS)
            name = html.escape(directory.name)
            trials.append(f'<tr><td><a href="{name}/replay.html">{name}</a></td>{cells}</tr>')
        selected = calibration / "selected.txt"
        choice = selected.read_text(errors="replace").strip() if selected.exists() else "INCOMPLETE"
        table = '<table><tr><th>Variante</th>' + ''.join(f'<th>{s}</th>' for s in SCENARIOS) + '</tr>' + ''.join(trials) + '</table>'
        (calibration / "index.html").write_text('<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>H2.4-R3 — calibração</title>' + style + '<p><a href="../../index.html">Voltar à comparação geral</a></p><h1>Calibração da papa-mosca</h1><p>Seleção: ' + html.escape(choice) + '</p><p><a href="summary.tsv">Métricas e parâmetros (TSV)</a> · <a href="selected.txt">Seleção</a></p>' + table + '</html>', encoding="utf-8")
        extra = f'<p><a href="{SPECIES[0]}/calibration/index.html">Comparar todas as calibrações da papa-mosca</a> — seleção: {html.escape(choice)}</p>'
    for name in SPECIES:
        motion = root / name / "motion-calibration"
        if not motion.is_dir():
            continue
        trials = []
        for directory in sorted(p for p in motion.iterdir() if p.is_dir()):
            _, data = render_replay(directory, errors)
            cells = ''.join(f'<td>{html.escape(data["scenarios"][s]["status"])}</td>' for s in SCENARIOS)
            variant = html.escape(directory.name)
            trials.append(f'<tr><td><a href="{variant}/replay.html">{variant}</a></td>{cells}</tr>')
        selected = motion / "selected.txt"
        choice = selected.read_text(errors="replace").strip() if selected.exists() else "INCOMPLETE"
        table = '<table><tr><th>Variante</th>' + ''.join(f'<th>{s}</th>' for s in SCENARIOS) + '</tr>' + ''.join(trials) + '</table>'
        (motion / "index.html").write_text('<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>H3.1 — pose</title>' + style + '<p><a href="../../index.html">Voltar à comparação geral</a></p><h1>Oscilação corporal</h1><p>Seleção mecânica: ' + html.escape(choice) + '</p><p><a href="summary.tsv">Métricas comparativas</a></p>' + table + '</html>', encoding="utf-8")
        extra += f'<p><a href="{name}/motion-calibration/index.html">{html.escape(name)} — comparar oscilação corporal</a> · seleção: {html.escape(choice)}</p>'
    for name in SPECIES:
        calibration = root / name / "stride-calibration"
        if not calibration.is_dir():
            continue
        trials = []
        for directory in sorted(p for p in calibration.iterdir() if p.is_dir()):
            _, data = render_replay(directory, errors, back="../index.html")
            cells = ''.join(f'<td>{html.escape(data["scenarios"][s]["status"])}</td>' for s in SCENARIOS)
            variant = html.escape(directory.name)
            trials.append(f'<tr><td><a href="{variant}/replay.html">{variant}</a></td>{cells}</tr>')
        selected = calibration / "selected.txt"
        choice = selected.read_text(errors="replace").strip() if selected.exists() else "INCOMPLETE"
        table = '<table><tr><th>Variante</th>' + ''.join(f'<th>{s}</th>' for s in SCENARIOS) + '</tr>' + ''.join(trials) + '</table>'
        (calibration / "index.html").write_text('<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>H3.2a — passada</title>' + style + '<p><a href="../../index.html">Voltar à comparação geral</a></p><h1>Comprimento e curvatura da passada</h1><p>Seleção: ' + html.escape(choice) + ' (NONE = nenhum candidato atingiu todos os gates; replay principal mostra controle)</p><p><a href="summary.tsv">Métricas e parâmetros</a></p>' + table + '</html>', encoding="utf-8")
        extra += f'<p><a href="{name}/stride-calibration/index.html">{html.escape(name)} — comparar passadas e curvas</a> · seleção: {html.escape(choice)}</p>'
    (root / "index.html").write_text('<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>AranhaPet — replays</title>' + style + '<h1>AranhaPet — comparação dinâmica</h1><p>Abra a espécie para reproduzir cada cenário, inclusive o primeiro frame rejeitado. NOT RUN indica ausência de dados, não aprovação.</p><table><tr><th>Espécie</th>' + ''.join(f'<th>{s}</th>' for s in SCENARIOS) + '</tr>' + ''.join(rows) + '</table>' + extra + '<p>Logs: <a href="dynamic.log">dynamic.log</a> · <a href="status.txt">status.txt</a></p></html>', encoding="utf-8")
    if errors:
        raise ValueError('; '.join(errors))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: h24_replay.py ARTIFACT_DIR")
    generate(Path(sys.argv[1]))
