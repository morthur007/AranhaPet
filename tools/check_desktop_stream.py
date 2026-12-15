#!/usr/bin/env python3
"""Validate APF1 output without GNOME. Use with a finite runtime capture."""
import argparse
import struct
from pathlib import Path

MAX_PACKET = 16 * 1024 * 1024


def frames(path):
    with path.open('rb') as f:
        while prefix := f.read(4):
            assert len(prefix) == 4, 'truncated length'
            (n,) = struct.unpack('<I', prefix)
            assert 24 <= n <= MAX_PACKET
            payload = f.read(n)
            assert len(payload) == n
            magic, tick, width, height, count = struct.unpack_from('<4sQIII', payload)
            assert magic == b'APF1' and 0 < width <= 16384 and 0 < height <= 16384 and count <= 64
            pos = 24
            ids = set()
            spiders = 0
            for _ in range(count):
                assert pos + 32 <= n
                kind, ident, x, y, w, h, flags = struct.unpack_from('<IQiiIII', payload, pos)
                pos += 32
                key = kind, ident
                assert kind in range(1, 5) and key not in ids and flags <= 1
                ids.add(key)
                assert 1 <= w <= 2048 and 1 <= h <= 2048
                assert abs(x) <= 100000 and abs(y) <= 100000
                end = pos + w * h * 4
                assert end <= n
                pixels = memoryview(payload)[pos:end]
                # Sample the actual premultiplied contract, including transparent pixels.
                for off in range(0, len(pixels), 4 * 17):
                    r, g, b, a = pixels[off:off+4]
                    assert max(r, g, b) <= a, 'not premultiplied RGBA'
                if kind == 1:
                    spiders += 1
                pos = end
            assert pos == n
            yield tick, width, height, spiders


def check(path, count, stride):
    rows = list(frames(path))
    assert len(rows) == count, (path, len(rows), count)
    assert all(b[0] - a[0] == stride for a, b in zip(rows, rows[1:])), 'non-contiguous ticks'
    assert all(row[3] == 5 for row in rows), 'expected initial five spiders'
    print(f'{path}: {len(rows)} frames, ticks {rows[0][0]}–{rows[-1][0]}, viewport {rows[0][1]}x{rows[0][2]}')
    return rows


if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('capture', type=Path)
    ap.add_argument('resume', type=Path)
    ap.add_argument('--frames', type=int, default=60)
    ap.add_argument('--resume-frames', type=int, default=12)
    ap.add_argument('--fps', type=int, choices=[30, 60], default=60)
    args = ap.parse_args()
    a = check(args.capture, args.frames, 240 // args.fps)
    b = check(args.resume, args.resume_frames, 240 // args.fps)
    assert b[0][0] == a[-1][0] + 240 // args.fps, 'snapshot did not resume at the next tick'
    assert a[0][1:3] == b[0][1:3], 'viewport changed unexpectedly'
    print('APF1 + retomada: OK')
