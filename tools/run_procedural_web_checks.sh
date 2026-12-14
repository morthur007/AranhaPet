#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir=${1:-out/intervencao3}
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

cargo test --locked -p spider-bridge --test procedural_web
cargo run --locked --release -p spider-bridge --example procedural_web -- "$out_dir"
python3 tools/spatial_viewer/build.py "$out_dir/latrodectus-teia.jsonl" "$out_dir/latrodectus-teia.html"
(
    cd "$out_dir"
    python3 -m zipfile -c aranhapet-intervencao3-teia.zip latrodectus-teia.html teia-eventos.tsv
)
python3 -m unittest discover -s tools/spatial_viewer
cat "$out_dir/teia-eventos.tsv"
