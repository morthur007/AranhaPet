#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/desktop-checks}
mkdir -p "$out"
# Isolated state: never opens the real desktop session's checkpoint.
work=$(mktemp -d "$out/run.XXXXXX")
python3 -m unittest discover -s tools/spider_assets -v
cargo fmt --all -- --check
cargo clippy --locked -p spider-bridge -p spider-render --all-targets -- -D warnings
cargo test --locked -p spider-render
cargo test --locked -p spider-bridge --bin aranhapet-desktop --test desktop_habitat --test shared_life
cargo build --locked --release -p spider-bridge --bin aranhapet-desktop --target-dir "$PWD/target"
if command -v node >/dev/null; then node tools/test_desktop_protocol.mjs; fi
if command -v glib-compile-schemas >/dev/null; then glib-compile-schemas --strict --dry-run platforms/gnome/schemas; fi
args=(--root "$PWD" --state "$work/world.ron" --width 1920 --height 1040 --scale 10 --fps 60 --unpaced)
target/release/aranhapet-desktop "${args[@]}" --frames 60 > "$work/first.apf"
target/release/aranhapet-desktop "${args[@]}" --frames 12 > "$work/resume.apf"
python3 tools/check_desktop_stream.py "$work/first.apf" "$work/resume.apf"
if command -v node >/dev/null; then node tools/test_desktop_protocol.mjs "$work/first.apf"; fi
printf '\nValidação do runtime e do protocolo concluída: %s\n' "$work"
