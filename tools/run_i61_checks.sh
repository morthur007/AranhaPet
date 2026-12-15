#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i61}
mkdir -p "$out"; out=$(cd "$out" && pwd)
logs="$out/logs"; mkdir -p "$logs"; : > "$out/status.tsv"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/provenance.txt" 2>&1
run() {
    local name=$1; shift
    printf '\n=== %s ===\n' "$name"
    "$@" > "$logs/$name.log" 2>&1
    local result=$?
    if (( result == 0 )); then printf '%s\tPASS\n' "$name" | tee -a "$out/status.tsv"
    else printf '%s\tFAIL (%s)\n' "$name" "$result" | tee -a "$out/status.tsv"; tail -n 100 "$logs/$name.log"; fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run new-biology cargo test --locked --release -p spider-bridge --test biology_i6
run snapshot-tests cargo test --locked --release -p spider-bridge --test snapshot_i5
run shared-tests cargo test --locked --release -p spider-bridge --test shared_life --test cognition_i4 --test social_interactions
run legacy-tests cargo test --locked --release -p spider-bridge --lib --test procedural_hunt --test procedural_gait --test procedural_web --test planar_web
run build cargo build --locked --release -p spider-bridge --example procedural_world
bin=target/release/examples/procedural_world
if [[ -x "$bin" ]] && grep -q $'^build\tPASS$' "$out/status.tsv"; then
    run world "$bin" "$out/world" 180 --community --seed 45 --replay
    run seed913 "$bin" "$out/seed913" 180 --community --seed 913
    run seed2731 "$bin" "$out/seed2731" 180 --community --seed 2731
    run ambush "$bin" "$out/ambush" 20 --phidippus 0 --trochosa 0 --misumena 1 --no-prey --encounter ambush --replay
    run courtship "$bin" "$out/courtship" 40 --phidippus 0 --trochosa 0 --maratus 1 --maratus-females 1 --no-prey --encounter courtship --replay
    run single "$bin" "$out/single" 30 --phidippus 0 --trochosa 0 --maratus 1 --no-prey --replay
    run mixed-couple "$bin" "$out/mixed-couple" 120 --community --maratus-females 1 --seed 913 --replay
    run scarcity "$bin" "$out/scarcity" 900 --phidippus 0 --trochosa 0 --maratus 1 --misumena 1 --no-prey --no-water
    run resume "$bin" "$out/resume" 15 --resume "$out/world/world.ron"
    run uninterrupted "$bin" "$out/uninterrupted" 195 --community --seed 45
    run fingerprint cmp "$out/resume/fingerprint.txt" "$out/uninterrupted/fingerprint.txt"
    run live-smoke python3 tools/test_live_world.py "$bin" "$out/live-smoke"
    run i6-live-smoke python3 tools/i6_live_smoke.py "$bin" "$out/live-new"
    for name in world ambush courtship single mixed-couple; do
        if [[ -f "$out/$name/world.jsonl" ]]; then run "html-$name" python3 tools/shared_world_viewer.py "$out/$name/world.jsonl" "$out/$name.html"; fi
    done
    run biology-gate python3 tools/i6_report.py "$out"
    run gesture-gate python3 tools/i61_gesture_report.py "$out"
fi
(
 cd "$out" || exit 1
 python3 - <<'PYZIP'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
name='aranhapet-naturalidade-i61-resultados.zip'
with ZipFile(name,'w',ZIP_DEFLATED,compresslevel=5) as z:
    for p in sorted(Path('.').rglob('*')):
        if p.is_file() and p.name not in {name,'.live.lock'} and p.suffix!='.jsonl':
            z.write(p,p.as_posix())
PYZIP
)
cat "$out/status.tsv"
printf '\nResultados: %s/aranhapet-naturalidade-i61-resultados.zip\n' "$out"
if grep -q $'\tFAIL' "$out/status.tsv"; then exit 1; fi
