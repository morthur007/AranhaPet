#!/usr/bin/env bash
# Usage: bash tools/run_spider_train_audit.sh CHECKPOINT [SPECIES] [SOURCE_COMMIT]
set -euo pipefail
cd "$(dirname "$0")/.."
checkpoint=$(realpath "${1:?checkpoint required}")
species=${2:-phidippus_regius}
source_commit=${3:-$(git rev-parse HEAD)}
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-audit-XXXXXX)")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; sha256sum "$checkpoint"; rustc -V; cargo -V; } > "$out/provenance.txt"
# Always archive logs, including failed runs. Never overwrite the input policy.
finish() { tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"; echo "ARCHIVE=$out.tar.gz"; }
trap finish EXIT
cargo build --release --locked -p spider-train --bin spider-train-r3 2>&1 | tee "$out/build.log"
for fraction in 0.3 0.4 0.5 0.6; do
    folder="$out/fraction-$fraction"
    target/release/spider-train-r3 audit --species "$species" --checkpoint "$checkpoint" --source-commit "$source_commit" --seed 54321 --fraction "$fraction" --episodes 128 --ticks 1200 --replays 8 --out "$folder" 2>&1 | tee "$out/audit-$fraction.log"
    python3 tools/es_audit_html.py "$folder"
done
printf '%s\n' '<!doctype html><meta charset="utf-8"><title>ES audit</title><h1>Auditoria ES</h1><ul>' > "$out/index.html"
for fraction in 0.3 0.4 0.5 0.6; do printf '<li><a href="fraction-%s/index.html">Currículo %s</a></li>\n' "$fraction" "$fraction" >> "$out/index.html"; done
printf '</ul>\n' >> "$out/index.html"
echo "REPORT=$out/index.html"
