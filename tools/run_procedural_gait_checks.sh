#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir=${1:-out/intervencao1}
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

cargo test --locked -p spider-bridge --test procedural_gait
cargo run --locked --release -p spider-bridge --example procedural_lab -- --replays "$out_dir"
for species in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do
    python3 tools/spatial_viewer/build.py "$out_dir/$species.jsonl" "$out_dir/$species.html"
done
python3 tools/spatial_viewer/procedural_sheet.py "$out_dir"
python3 -m unittest discover -s tools/spatial_viewer
