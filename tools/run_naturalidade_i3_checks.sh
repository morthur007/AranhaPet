#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i3}
mkdir -p "$out"
out=$(cd "$out" && pwd)
logs="$out/logs"
mkdir -p "$logs"
: > "$out/status.tsv"
{
    git rev-parse HEAD
    git status --short
    rustc --version
    cargo --version
} > "$out/provenance.txt" 2>&1
run() {
    local name=$1
    shift
    printf '\n=== %s ===\n' "$name"
    "$@" > "$logs/$name.log" 2>&1
    local result=$?
    if (( result == 0 )); then
        printf '%s\tPASS\n' "$name" | tee -a "$out/status.tsv"
    else
        printf '%s\tFAIL (%s)\n' "$name" "$result" | tee -a "$out/status.tsv"
        tail -n 60 "$logs/$name.log"
    fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run shared-tests cargo test --locked --release -p spider-bridge --test shared_life
run legacy-tests cargo test --locked --release -p spider-bridge --lib --test procedural_hunt --test procedural_gait --test procedural_web --test planar_web
run build cargo build --locked --release -p spider-bridge --example procedural_world
bin=target/release/examples/procedural_world
if [[ -x "$bin" ]] && grep -q $'^build\tPASS$' "$out/status.tsv"; then
    run seed45 "$bin" "$out/seed45" 120 --seed 45 --replay
    run seed913 "$bin" "$out/seed913" 120 --seed 913
    run seed2731 "$bin" "$out/seed2731" 120 --seed 2731
    run scarcity "$bin" "$out/scarcity" 900 --no-prey --no-water
    run resume "$bin" "$out/resume" 15 --resume "$out/seed45/world.ron"
    run uninterrupted "$bin" "$out/uninterrupted" 135 --seed 45
    run html python3 tools/shared_world_viewer.py "$out/seed45/world.jsonl" "$out/world.html"
    run report python3 tools/naturalidade_i3_report.py "$out"
fi
(
    cd "$out" || exit 1
    # Keep the compact replay, logs and measurements, not the redundant raw trace.
    python3 - <<'PY'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
name = "aranhapet-naturalidade-i3-resultados.zip"
with ZipFile(name, "w", ZIP_DEFLATED, compresslevel=5) as z:
    for p in sorted(Path(".").rglob("*")):
        if p.is_file() and p.name != name and p.suffix != ".jsonl":
            z.write(p, p.as_posix())
PY
)
cat "$out/status.tsv"
printf '\nResultados: %s/aranhapet-naturalidade-i3-resultados.zip\n' "$out"
if grep -q $'\tFAIL' "$out/status.tsv"; then exit 1; fi
