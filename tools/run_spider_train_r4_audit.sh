#!/usr/bin/env bash
# Usage: bash tools/run_spider_train_r4_audit.sh path/to/spider-train-audit-XXXXXX [species]
set -euo pipefail
source_dir=$(realpath "${1:?R3 audit directory required}")
species=${2:-phidippus_regius}
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-r4-audit-XXXXXX)")
finish() { tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"; echo "ARCHIVE=$out.tar.gz"; }
trap finish EXIT
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; echo "source=$source_dir"; } > "$out/provenance.txt"
cargo build --release --locked -p spider-train --bin spider-train-r4 2>&1 | tee "$out/build.log"
printf 'trace\tmode\tframes\talive\tfirst_spatial_failure\tterminal_class\tplanar_proxy_frames\tspatial_proxy_pass_frames\thash\n' > "$out/spatial-summary.tsv"
count=0
while IFS= read -r -d '' f; do
    relative=${f#"$source_dir/"}
    mkdir -p "$out/$(dirname "$relative")"
    mode=${relative##*-}; mode=${mode%.tsv}
    sha256sum "$f" >> "$out/input-hashes.txt"
    row=$(target/release/spider-train-r4 spatialize --species "$species" --trace "$f" --out "$out/$relative")
    printf '%s\t%s\t%s\n' "$relative" "$mode" "$row" | tee -a "$out/spatial-summary.tsv"
    count=$((count+1))
done < <(find "$source_dir" -type f \( -name '*-baseline.tsv' -o -name '*-policy.tsv' \) -print0 | sort -z)
(( count > 0 )) || { echo 'no frozen R3 traces found' >&2; exit 1; }
python3 tools/es_r4_html.py "$out"
echo "REPORT=$out/index.html"
