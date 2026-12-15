// All coordinates are GNOME logical desktop pixels; no per-monitor scaling.
// Find a rectangular, entirely visible habitat rather than using a bounding
// box with invisible holes. This is pure JS and is tested outside Shell.
const right = r => r.x + r.width;
const bottom = r => r.y + r.height;
const overlap = (a,b) => Math.max(0,Math.min(right(a),right(b))-Math.max(a.x,b.x)) * Math.max(0,Math.min(bottom(a),bottom(b))-Math.max(a.y,b.y));
const valid = r => r && [r.x,r.y,r.width,r.height].every(Number.isSafeInteger) && r.width >= 320 && r.height >= 240;
const contains = (r,x,y) => r.x <= x && x < right(r) && r.y <= y && y < bottom(r);
export function selectHabitat(areas, primaryIndex, mode) {
    const usable = areas.filter(valid);
    const primary = usable.find(r => r.index === primaryIndex) ?? usable[0];
    if (!primary) return null;
    const single = (r, reason = '') => r ? {area:{x:r.x,y:r.y,width:r.width,height:r.height},indices:[r.index],reason} : null;
    if (mode === 'primary') return single(primary);
    if (mode === 'secondary') return single(usable.find(r => r.index !== primary.index));
    if (mode !== 'all') return single(primary, 'modo desconhecido');
    if (usable.length === 1) return single(primary);
    const xs = [...new Set(usable.flatMap(r => [r.x,right(r)]))].sort((a,b)=>a-b);
    const ys = [...new Set(usable.flatMap(r => [r.y,bottom(r)]))].sort((a,b)=>a-b);
    // Prefix sum of uncovered cells, so even a one-pixel gap is rejected.
    const holes = Array.from({length:ys.length},()=>Array(xs.length).fill(0));
    for(let j=1;j<ys.length;j++) for(let i=1;i<xs.length;i++) {
        const covered=usable.some(r=>contains(r,(xs[i-1]+xs[i])/2,(ys[j-1]+ys[j])/2));
        holes[j][i]=holes[j-1][i]+holes[j][i-1]-holes[j-1][i-1]+Number(!covered);
    }
    let best=null;
    for(let l=0;l<xs.length-1;l++) for(let r=l+1;r<xs.length;r++)
        for(let t=0;t<ys.length-1;t++) for(let b=t+1;b<ys.length;b++) {
            if(holes[b][r]-holes[t][r]-holes[b][l]+holes[t][l]) continue;
            const area={x:xs[l],y:ys[t],width:xs[r]-xs[l],height:ys[b]-ys[t]};
            if(!valid(area)||area.width>16384||area.height>16384) continue;
            // Ignore mirrored/overlapping outputs that add no unique territory.
            const indices=usable.filter(m=>overlap(area,m)>0).map(m=>m.index);
            const surfaces=new Set(usable.filter(m=>indices.includes(m.index)).map(m=>`${m.x},${m.y},${m.width},${m.height}`)).size;
            const size=area.width*area.height;
            // Prefer traversing multiple outputs, then maximize visible area.
            if(!best||surfaces>best.surfaces||(surfaces===best.surfaces&&size>best.size)||
                (surfaces===best.surfaces&&size===best.size&&indices.includes(primary.index)&&!best.indices.includes(primary.index)))
                best={area,indices,surfaces,size};
        }
    if(!best||best.surfaces<2) return single(primary,'sem retângulo contínuo entre as áreas úteis');
    const reason=best.indices.length<usable.length?'parte dos monitores não cabe em um habitat retangular contínuo':'';
    return {area:best.area,indices:best.indices,reason};
}
