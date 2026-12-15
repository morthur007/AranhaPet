import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
const load=async name=>import(`data:text/javascript;base64,${(await readFile(new URL(`../platforms/gnome/${name}`,import.meta.url))).toString('base64')}`);
const {selectHabitat}=await load('monitor-layout.js');
const {validPopulation,parseColony,listColonies,ORIGINAL}=await load('colonies.js');
const m=(index,x,y,width,height)=>({index,x,y,width,height});
const side=[m(0,0,40,1920,1040),m(1,1920,40,1920,1040)];
assert.deepEqual(selectHabitat(side,0,'all'),{area:{x:0,y:40,width:3840,height:1040},indices:[0,1],reason:''});
assert.deepEqual(selectHabitat(side,0,'secondary').area,{x:1920,y:40,width:1920,height:1040});
assert.deepEqual(selectHabitat(side,1,'primary').indices,[1]);
assert.deepEqual(selectHabitat(side,1,'secondary').indices,[0]);
assert.equal(selectHabitat([side[0]],0,'secondary'),null);
const left=[m(0,0,40,1920,1040),m(1,-1280,100,1280,720)];
assert.deepEqual(selectHabitat(left,0,'all').area,{x:-1280,y:100,width:3200,height:720});
const vertical=[m(0,0,0,1920,1080),m(1,300,-900,1600,900)];
assert.deepEqual(selectHabitat(vertical,0,'all').area,{x:300,y:-900,width:1600,height:1980});
const gap=[side[0],m(1,1921,40,1920,1040)];
assert.deepEqual(selectHabitat(gap,0,'all').indices,[0]);
const diagonal=[side[0],m(1,1920,1080,1920,1040)];
assert.deepEqual(selectHabitat(diagonal,0,'all').indices,[0]);
assert.deepEqual(selectHabitat([side[0],m(1,0,40,1920,1040)],0,'all').indices,[0]);
const triple=[...side,m(2,3840,40,1280,1040)];
assert.equal(selectHabitat(triple,0,'all').area.width,5120);
// Cross-check no visible habitat contains an uncovered cell (randomized layouts).
let seed=912;
function rng(n){seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed%n;}
for(let i=0;i<200;i++){
    const a=[m(0,0,0,800,600),m(1,800,rng(1000)-500,400+rng(800),300+rng(700)),m(2,-640,rng(1000)-500,640,480)];
    const s=selectHabitat(a,0,'all').area;
    const xs=[s.x,s.x+s.width,...a.flatMap(r=>[r.x,r.x+r.width])].filter(x=>x>=s.x&&x<=s.x+s.width).sort((x,y)=>x-y);
    const ys=[s.y,s.y+s.height,...a.flatMap(r=>[r.y,r.y+r.height])].filter(y=>y>=s.y&&y<=s.y+s.height).sort((x,y)=>x-y);
    for(let x=1;x<xs.length;x++) for(let y=1;y<ys.length;y++){
        if(xs[x]===xs[x-1]||ys[y]===ys[y-1])continue;
        const cx=(xs[x]+xs[x-1])/2,cy=(ys[y]+ys[y-1])/2;
        assert(a.some(r=>r.x<=cx&&cx<r.x+r.width&&r.y<=cy&&cy<r.y+r.height));
    }
}
assert(validPopulation([0,2,1,3,0]));
assert(validPopulation([8,0,0,0,0]));
for(const v of [[0,0,0,0,0],[2,2,2,2,1],[-1,0,0,1,2],[1,1,1,1],[1.5,0,0,0,0]]) assert(!validPopulation(v));
const record='12345678-1234-1234-1234-123456789abc:0,2,1,3,0';
assert.equal(parseColony(ORIGINAL).file,'world.ron');
assert.equal(parseColony(record).file,'world-12345678-1234-1234-1234-123456789abc.ron');
assert.equal(parseColony('../escape:1,0,0,0,0'),null);
assert.equal(parseColony('original:2,0,0,0,0'),null);
assert.equal(listColonies([record,record,ORIGINAL,'bad']).length,2);
console.log('Configuração: monitores alinhados, negativos, verticais, lacunas, espelhamento, 200 layouts e colônias: OK');
