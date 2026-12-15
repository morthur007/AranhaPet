#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i4}
mkdir -p "$out"
out=$(cd "$out" && pwd)
logs="$out/logs"; mkdir -p "$logs"; : > "$out/status.tsv"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/provenance.txt" 2>&1
run() {
    local name=$1; shift
    printf '\n=== %s ===\n' "$name"
    "$@" > "$logs/$name.log" 2>&1
    local result=$?
    if (( result == 0 )); then printf '%s\tPASS\n' "$name" | tee -a "$out/status.tsv"
    else printf '%s\tFAIL (%s)\n' "$name" "$result" | tee -a "$out/status.tsv"; tail -n 80 "$logs/$name.log"; fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run shared-tests cargo test --locked --release -p spider-bridge --test shared_life --test social_interactions --test cognition_i4
run legacy-tests cargo test --locked --release -p spider-bridge --lib --test procedural_hunt --test procedural_gait --test procedural_web --test planar_web
run build cargo build --locked --release -p spider-bridge --example procedural_world
bin=target/release/examples/procedural_world
if [[ -x "$bin" ]] && grep -q $'^build\tPASS$' "$out/status.tsv"; then
    for seed in 45 913 2731; do run "seed$seed" "$bin" "$out/seed$seed" 120 --seed "$seed" --replay; done
    run group "$bin" "$out/group" 120 --seed 913 --phidippus 2 --trochosa 2 --replay
    run single "$bin" "$out/single" 45 --phidippus 1 --trochosa 0 --no-prey --no-water --replay
    run scarcity "$bin" "$out/scarcity" 900 --phidippus 1 --trochosa 0 --no-prey --no-water
    run resume "$bin" "$out/resume" 15 --resume "$out/group/world.ron"
    run uninterrupted "$bin" "$out/uninterrupted" 135 --seed 913 --phidippus 2 --trochosa 2
    for case in face jump wolf corner; do
        run "$case" "$bin" "$out/$case" 8 --no-prey --no-water --encounter "$case" --replay
        if [[ -s "$out/$case/world.jsonl" ]]; then run "html-$case" python3 tools/shared_world_viewer.py "$out/$case/world.jsonl" "$out/$case.html"; fi
    done
    run html-world python3 tools/shared_world_viewer.py "$out/seed45/world.jsonl" "$out/world.html"
    run html-group python3 tools/shared_world_viewer.py "$out/group/world.jsonl" "$out/group.html"
    run html-single python3 tools/shared_world_viewer.py "$out/single/world.jsonl" "$out/single.html"
    run report python3 tools/i4_report.py "$out"
fi
(
    cd "$out" || exit 1
    python3 - <<'PY'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
name='aranhapet-naturalidade-i4-resultados.zip'
with ZipFile(name,'w',ZIP_DEFLATED,compresslevel=5) as z:
    for p in sorted(Path('.').rglob('*')):
        if p.is_file() and p.name!=name and p.suffix!='.jsonl':z.write(p,p.as_posix())
PY
)
cat "$out/status.tsv"
printf '\nResultados: %s/aranhapet-naturalidade-i4-resultados.zip\n' "$out"
if grep -q $'\tFAIL' "$out/status.tsv"; then exit 1; fi
