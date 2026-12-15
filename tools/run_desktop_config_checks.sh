#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Preserve the old regression suite, including the premultiplied-alpha fix.
bash tools/run_desktop_checks.sh
if command -v node >/dev/null; then node tools/test_desktop_configuration.mjs; else echo 'Node ausente: teste JS de layout não executado' >&2; fi
work=$(mktemp -d out/desktop-checks/config.XXXXXX)
bin=target/release/aranhapet-desktop
args=(--root "$PWD" --state "$work/multi.ron" --width 3840 --height 1040 --scale 10 --fps 60 --unpaced)
"$bin" "${args[@]}" --population 0,1,1,1,0 --frames 12 > "$work/multi.apf"
# A conflicting population request must NOT replace the saved world.
"$bin" "${args[@]}" --population 1,0,0,0,0 --frames 6 > "$work/resume.apf"
"$bin" --root "$PWD" --state "$work/single.ron" --width 1920 --height 1040 --scale 10 --fps 60 --unpaced --population 0,0,1,0,0 --frames 6 > "$work/single.apf"
if "$bin" --root "$PWD" --state "$work/invalid.ron" --population 8,1,0,0,0 --frames 1 --unpaced --headless; then
    echo 'População inválida foi aceita' >&2; exit 1
fi
test ! -e "$work/invalid.ron"
PYTHONPATH=tools python3 - "$work" <<'PY'
from pathlib import Path
from check_desktop_stream import frames
import sys
p=Path(sys.argv[1]); a=list(frames(p/'multi.apf')); b=list(frames(p/'resume.apf')); c=list(frames(p/'single.apf'))
assert len(a)==12 and len(b)==6 and len(c)==6
assert all(r[3]==3 and r[1:3]==(3810,1010) for r in a+b), (a,b)
assert b[0][0]==a[-1][0]+4
assert all(r[3]==1 and r[1:3]==(1890,1010) for r in c), c
assert c[0][0]==0
print('Colônias independentes, população configurável, viewport de dois monitores e retomada: OK')
PY
