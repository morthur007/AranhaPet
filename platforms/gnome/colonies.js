// Stable profile identities; world.ron remains the original checkpoint.
export const SPECIES = ['Papa-mosca real','Aranha-lobo','Aranha-pavão macho','Aranha-pavão fêmea','Aranha-caranguejo fêmea'];
export const ORIGINAL = 'original:1,1,1,1,1';
export function validPopulation(counts) {
    return Array.isArray(counts) && counts.length === 5 && counts.every(n=>Number.isInteger(n)&&n>=0&&n<=8) && counts.reduce((a,b)=>a+b,0)>=1 && counts.reduce((a,b)=>a+b,0)<=8;
}
export function parseColony(record) {
    if(typeof record!=='string') return null;
    const m=/^(original|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}):([0-8](?:,[0-8]){4})$/.exec(record);
    if(!m) return null;
    const counts=m[2].split(',').map(Number);
    if(!validPopulation(counts)||(m[1]==='original'&&record!==ORIGINAL)) return null;
    return {id:m[1],counts,record,file:m[1]==='original'?'world.ron':`world-${m[1]}.ron`};
}
export function listColonies(records) {
    const result=[parseColony(ORIGINAL)];
    const ids=new Set(['original']);
    for(const record of records) {
        const c=parseColony(record);
        if(c&&!ids.has(c.id)) {result.push(c);ids.add(c.id);}
    }
    return result;
}
export function describeColony(c) {
    return c.id==='original'?'Original (checkpoint anterior)':`${c.id.slice(0,8)} — ${c.counts.reduce((a,b)=>a+b,0)} aranha(s) [${c.counts.join('/')}]`;
}
