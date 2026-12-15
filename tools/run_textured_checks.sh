#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/textured}
frames=${2:-120}
scale=${3:-12}
python3 -m unittest discover -s tools/spider_assets -v
cargo fmt --all -- --check
cargo clippy --locked -p spider-render -p spider-bridge --all-targets -- -D warnings
cargo test --locked -p spider-render
cargo run --locked --release -p spider-bridge --example textured_shared -- "$out" "$frames" "$scale"
python3 tools/spider_assets/build_replay.py "$out"
