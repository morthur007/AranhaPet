// Run the actual inline viewer script, stubbing only browser/WebGL interfaces.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const template = fs.readFileSync(path.join(__dirname, 'viewer.html'), 'utf8');
const source = template.match(/<script>\s*([\s\S]*?)<\/script>/)[1];
const poses = Array.from({length: 4}, (_, tick) => ({
    tick, body: [0, 0, 32], angles: [0, 0, 0, 0, 0], issues: 0,
    legs: Array.from({length: 8}, () => ({stance: true, target: [1, 2, 0],
        radii: Array(7).fill(1), joints: null}))
}));
const gl = new Proxy({}, {get: (_, key) => {
    if (key === 'getShaderParameter' || key === 'getProgramParameter') return () => true;
    return () => 0;
}});
let callback;
const elements = new Map();
function element(id) {
    if (!elements.has(id)) elements.set(id, {
        value: id === 'speed' ? '1' : id === 'projection' ? 'orbit' : '0',
        checked: id === 'follow', clientWidth: 640, clientHeight: 480,
        textContent: id === 'poses' ? JSON.stringify(poses) : '',
        getContext: () => gl, addEventListener() {}
    });
    return elements.get(id);
}
const context = vm.createContext({document: {getElementById: element},
    window: {addEventListener() {}}, devicePixelRatio: 1,
    performance: {now: () => 1000}, requestAnimationFrame: fn => {callback = fn;}});
vm.runInContext(source, context);
function tick(now, expected) {
    assert.equal(typeof callback, 'function');
    const fn = callback; callback = null; fn(now);
    assert.match(element('status').textContent, new RegExp(`^Tick ${expected} ·`));
    assert.equal(Number(element('seek').value), expected);
    assert.equal(typeof callback, 'function');
}
// Initial RAF is earlier than performance.now(): old viewer indexes frames[-1].
tick(990, 0);
tick(1010, 1);
// Defensive behavior for an out-of-order timestamp, plus ordinary wraparound.
tick(1005, 1);
tick(1055, 0);
element('play').onclick(); tick(1100, 0);
element('prev').onclick(); tick(1120, 0);
element('next').onclick(); tick(1140, 1);
element('seek').value = '3'; element('seek').oninput(); tick(1160, 3);
element('next').onclick(); tick(1180, 3);
element('play').onclick(); tick(1200, 0);
console.log('Playback regression: PASS');

elements.clear();
for (const pose of poses) {
    pose.hunt = {
        phase: pose.tick === 3 ? 'Done' : pose.tick === 2 ? 'Land' : 'Flight',
        events: pose.tick === 3 ? ['Consumed'] : [],
        obstacles: [[[-2, -2], [2, 2]]],
        prey: [{kind: 'fly', state: pose.tick === 3 ? 'Consumed' : 'Free',
            position: [5, 5, 18], radius: 10, nutrition: pose.tick === 3 ? 1 : 0}],
    };
}
const cues = element('hunt-cues');
cues.children = [];
cues.appendChild = button => cues.children.push(button);
const createElement = () => ({
    dataset: {}, attrs: {},
    setAttribute(name, value) { this.attrs[name] = value; }
});
vm.runInNewContext(source, {document: {getElementById: element, createElement},
    window: {addEventListener() {}}, devicePixelRatio: 1,
    requestAnimationFrame: fn => {callback = fn;}});
tick(2000, 0);
assert.equal(element('speed').value, '.25');
assert.match(element('status').textContent, /Em voo/);
tick(2200, 3);
tick(2400, 3);
assert.match(element('status').textContent, /Alimentação concluída.*Mosca consumida/);
assert.equal(element('play').textContent, 'Repetir');
element('play').onclick();
tick(2410, 0);
assert.deepEqual(cues.children.map(button => button.textContent), ['Em voo','Pousar']);
cues.children[1].onclick();
tick(2420, 2);
assert.equal(cues.children[1].attrs['aria-current'], 'step');
assert.equal(element('play').textContent, 'Reproduzir');
console.log('Hunt replay regression: PASS');

elements.clear();
const webStages = ['Weave', 'Watch', 'Repair', 'Done'];
for (const pose of poses) {
    delete pose.hunt;
    pose.life = {seconds: pose.tick / 10, health: pose.tick === 3 ? 0 : .8,
        meals: 1, death: pose.tick === 3 ? 'Starvation' : null};
    pose.needs = {hunger: .58, energy: .7, fatigue: .3, hydration: .8,
        curiosity: .55, fear: pose.tick === 2 ? .4 : 0, silk: .6};
    pose.experience = {
        decision: {strategy: 'swift_wrap', candidates: [
            {strategy: 'swift_wrap', probability: .71, utility: .62, attempts: 0},
            {strategy: 'deliberate_wrap', probability: .65, utility: .57, attempts: 0},
        ]},
        outcome: pose.tick === 3
            ? {strategy: 'swift_wrap', success: true, cost: .12, benefit: 1}
            : null,
    };
    pose.senses = {
        focus: pose.tick === 0 ? null : {
            position: [4, -12], channel: 'silk', current: pose.tick === 1,
            uncertainty: 21, confidence: .6,
        },
        places: [{position: [0, 0], kind: 'anchor'}],
    };
    pose.web = {
        phase: webStages[pose.tick], silk: 3500,
        events: pose.tick === 1 ? ['Crossed', 'Broken'] : [],
        strands: [{points: [[-12, 0], [12, 0]], material: 'capture',
            condition: pose.tick === 1 ? 0 : 1, load: .2}],
        drawing: pose.tick === 0 ? {points: [[0, 0], [8, 8]], material: 'support'} : null,
        visitors: [{kind: 'cricket', state: 'Crossing', position: [0, 0, -18],
            radius: 5, lane: [[-20, 0, 30], [20, 0, -30]], visible: pose.tick === 1, nutrition: 0}],
    };
}
element('senses').checked = true;
const webCues = element('hunt-cues');
webCues.children = [];
webCues.appendChild = button => webCues.children.push(button);
vm.runInNewContext(source, {document: {getElementById: element, createElement},
    window: {addEventListener() {}}, devicePixelRatio: 1,
    requestAnimationFrame: fn => {callback = fn;}});
tick(2500, 0);
assert.deepEqual(webCues.children.map(button => button.textContent), ['Tecer', 'Esperar na teia', 'Reparar fio']);
webCues.children[1].onclick();
tick(2510, 1);
assert.match(element('status').textContent, /Z -18 u.*Fio rompeu.*Vibração da teia · ±21 u/);
webCues.children[2].onclick();
tick(2520, 2);
assert.equal(element('needs-panel').hidden, false);
assert.equal(element('need-value-fear').textContent, '40%');
assert.equal(element('need-meter-silk').value, .6);
assert.match(element('status').textContent, /Posição lembrada/);
element('senses').checked = false;
element('senses').onchange();
tick(2530, 2);
assert.doesNotMatch(element('status').textContent, /Posição lembrada/);
assert.equal(webCues.children[2].attrs['aria-current'], 'step');
element('play').onclick();
tick(2610, 3);
assert.equal(element('play').textContent, 'Repetir');
assert.match(element('experience-strategy').textContent, /Ir à presa rapidamente/);
assert.match(element('experience-candidates').textContent, /71% estimado/);
assert.match(element('experience-outcome').textContent, /sucesso.*custo 0.12/);
assert.match(element('status').textContent, /Morte por inanição.*Refeições 1/);
console.log('Web replay regression: PASS');
