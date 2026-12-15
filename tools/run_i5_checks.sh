#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i5}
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
    else printf '%s\tFAIL (%s)\n' "$name" "$result" | tee -a "$out/status.tsv"; tail -n 100 "$logs/$name.log"; fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run snapshot-tests cargo test --locked --release -p spider-bridge --test snapshot_i5
run shared-tests cargo test --locked --release -p spider-bridge --test shared_life --test cognition_i4 --test social_interactions
run legacy-tests cargo test --locked --release -p spider-bridge --lib --test procedural_hunt --test procedural_gait --test procedural_web --test planar_web
run build cargo build --locked --release -p spider-bridge --example procedural_world
bin=target/release/examples/procedural_world
if [[ -x "$bin" ]] && grep -q $'^build\tPASS$' "$out/status.tsv"; then
    run group "$bin" "$out/group" 120 --seed 913 --phidippus 2 --trochosa 2
    run resume "$bin" "$out/resume" 15 --resume "$out/group/world.ron"
    run uninterrupted "$bin" "$out/uninterrupted" 135 --seed 913 --phidippus 2 --trochosa 2
    run fingerprint cmp "$out/resume/fingerprint.txt" "$out/uninterrupted/fingerprint.txt"
    run live-smoke python3 tools/test_live_world.py "$bin" "$out/live-smoke"
    # I4 migration fixture only if supplied: does not overwrite original.
    if [[ -n "${I4_CHECKPOINT:-}" ]]; then
        run legacy-migration "$bin" "$out/migrated" 1 --resume "$I4_CHECKPOINT"
    fi
fi
(
    cd "$out" || exit 1
    python3 - <<'PYZIP'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
name='aranhapet-naturalidade-i5-resultados.zip'
with ZipFile(name,'w',ZIP_DEFLATED,compresslevel=5) as z:
    for p in sorted(Path('.').rglob('*')):
        if p.is_file() and p.name not in {name,'.live.lock'} and p.suffix!='.jsonl':
            z.write(p,p.as_posix())
PYZIP
)
cat "$out/status.tsv"
printf '\nResultados: %s/aranhapet-naturalidade-i5-resultados.zip\n' "$out"
if grep -q $'\tFAIL' "$out/status.tsv"; then exit 1; fi
