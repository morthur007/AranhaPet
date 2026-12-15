import assert from 'node:assert/strict';
import fs from 'node:fs';
import {decodeFrame} from '../platforms/gnome/protocol.js';
const packet = new Uint8Array(60), d = new DataView(packet.buffer);
d.setUint32(0, 0x31465041, true); d.setBigUint64(4, 240n, true);
d.setUint32(12, 1920, true); d.setUint32(16, 1000, true); d.setUint32(20, 1, true);
d.setUint32(24, 1, true); d.setBigUint64(28, 42n, true);
d.setInt32(36, -2, true); d.setInt32(40, 3, true); d.setUint32(44, 1, true); d.setUint32(48, 1, true);
packet.set([10, 20, 30, 40], 56);
const frame = decodeFrame(packet);
assert.equal(frame.tick, 240n);
assert.equal(frame.sprites[0].key, '1:42'); assert.equal(frame.sprites[0].x, -2);
assert.deepEqual([...frame.sprites[0].pixels], [10, 20, 30, 40]);
for (const n of [0, 23, 24, 55, 59]) assert.throws(() => decodeFrame(packet.subarray(0,n)));
for (const [offset, value] of [[0, 0], [20, 65], [24, 9], [44, 0], [48, 2049]]) {
    const bad = packet.slice(); new DataView(bad.buffer).setUint32(offset, value, true); assert.throws(() => decodeFrame(bad));
}
assert.throws(() => decodeFrame(new Uint8Array([...packet, 0])));
if (process.argv[2]) {
    const bytes = fs.readFileSync(process.argv[2]);
    let pos = 0, last = -1n, count = 0;
    while (pos < bytes.length) {
        const size = bytes.readUInt32LE(pos); pos += 4;
        const f = decodeFrame(bytes.subarray(pos,pos+size)); pos += size;
        assert(f.tick > last); last=f.tick; count++;
    }
    assert.equal(pos,bytes.length); console.log(`APF1 nativo: ${count} frames`);
}
console.log('APF1 JavaScript: OK');
