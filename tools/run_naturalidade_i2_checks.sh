#!/usr/bin/env bash
# The new planar ecology is tested independently of the historical scenario.
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i2}
mkdir -p "$out"
out=$(cd "$out" && pwd)
mkdir -p "$out/logs"
status="$out/status.tsv"
printf 'check\tstatus\n' > "$status"
{
    git rev-parse HEAD
    git status --short
    rustc --version
    cargo --version
} > "$out/provenance.txt" 2>&1
run() {
    local name=$1; shift
    printf '\n=== %s ===\n' "$name"
    if "$@" > "$out/logs/$name.log" 2>&1; then
        printf '%s\tPASS\n' "$name" | tee -a "$status"
    else
        local code=$?
        printf '%s\tFAIL (%s)\n' "$name" "$code" | tee -a "$status"
        tail -n 60 "$out/logs/$name.log"
    fi
}
run fmt cargo fmt --all --check
run clippy cargo clippy --locked -p spider-world -p spider-eco -p spider-bridge --all-targets -- -D warnings
run elastic cargo test --locked --release -p spider-world --lib elastic_silk
run planar cargo test --locked --release -p spider-bridge --test planar_web --lib
run legacy cargo test --locked --release -p spider-bridge --test procedural_web --test procedural_gait --test procedural_hunt
run viewer python3 -m unittest discover -s tools/spatial_viewer
run build cargo build --locked --release -p spider-bridge --example procedural_planar_web --example procedural_life
if grep -q $'^build\tPASS$' "$status"; then
    run seed45 target/release/examples/procedural_planar_web "$out/seed45" 45 240 --replay
    run seed913 target/release/examples/procedural_planar_web "$out/seed913" 913 240
    run seed2731 target/release/examples/procedural_planar_web "$out/seed2731" 2731 240
    run no-prey target/release/examples/procedural_planar_web "$out/no-prey" 45 240 --no-prey
    run life target/release/examples/procedural_life "$out/life" 60 --seed 45
    if [[ -s "$out/seed45/web.jsonl" ]]; then
        run html python3 tools/spatial_viewer/build.py "$out/seed45/web.jsonl" "$out/web-planar.html"
    fi
    run report python3 tools/naturalidade_i2_report.py "$out"
fi
python3 - "$out" <<'PY'
from pathlib import Path
import sys,zipfile
p=Path(sys.argv[1])
with zipfile.ZipFile(p/'aranhapet-naturalidade-i2-resultados.zip','w',compression=zipfile.ZIP_DEFLATED,compresslevel=5) as z:
    for f in sorted(p.rglob('*')):
        if f.is_file() and f.suffix in {'.log','.tsv','.txt','.html','.ron'}:
            z.write(f,f.relative_to(p))
PY
cat "$status"
printf '\nResultados: %s/aranhapet-naturalidade-i2-resultados.zip\n' "$out"
! grep -q 'FAIL' "$status"
