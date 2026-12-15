// APF1 binary decoder, deliberately free of GNOME dependencies.
export const MAX_PACKET = 16 * 1024 * 1024;
export function decodeFrame(bytes) {
    if (!(bytes instanceof Uint8Array) || bytes.length < 24 || bytes.length > MAX_PACKET)
        throw new Error('invalid APF1 length');
    const d = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    if (d.getUint32(0, true) !== 0x31465041)
        throw new Error('invalid APF1 magic');
    const tick = d.getBigUint64(4, true);
    const width = d.getUint32(12, true), height = d.getUint32(16, true);
    const count = d.getUint32(20, true);
    if (!width || !height || width > 16384 || height > 16384 || count > 64)
        throw new Error('invalid viewport or actor count');
    const sprites = [], ids = new Set();
    let pos = 24;
    for (let i = 0; i < count; i++) {
        if (pos + 32 > bytes.length) throw new Error('short APF1 record');
        const kind = d.getUint32(pos, true), id = d.getBigUint64(pos + 4, true);
        const x = d.getInt32(pos + 12, true), y = d.getInt32(pos + 16, true);
        const w = d.getUint32(pos + 20, true), h = d.getUint32(pos + 24, true);
        const flags = d.getUint32(pos + 28, true);
        pos += 32;
        const key = `${kind}:${id}`;
        if (kind < 1 || kind > 4 || ids.has(key) || !w || !h || w > 2048 || h > 2048 || Math.abs(x) > 100000 || Math.abs(y) > 100000 || flags > 1)
            throw new Error('invalid APF1 actor');
        const size = w * h * 4;
        if (pos + size > bytes.length) throw new Error('short APF1 pixels');
        sprites.push({key, kind, x, y, w, h, flags, pixels: bytes.subarray(pos, pos + size)});
        ids.add(key);
        pos += size;
    }
    if (pos !== bytes.length) throw new Error('trailing APF1 data');
    return {tick, width, height, sprites};
}
