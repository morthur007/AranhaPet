#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-r5-checks-XXXXXX)")
finish(){ tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"; echo "ARCHIVE=$out.tar.gz"; }
trap finish EXIT
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; } > "$out/provenance.txt"
failed=0
run(){ local name=$1; shift; if "$@" 2>&1 | tee "$out/$name.log"; then echo "$name=PASS" | tee -a "$out/status.txt"; else echo "$name=FAIL" | tee -a "$out/status.txt"; failed=1; return 1; fi; }
run fmt cargo fmt --all -- --check || true
run core cargo test --locked -p spider-core || true
run bridge cargo test --locked -p spider-bridge --lib || true
run train cargo test --locked -p spider-train || true
run clippy cargo clippy --locked -p spider-train -p spider-bridge -p spider-core --all-targets -- -D warnings || true
if run build cargo build --release --locked -p spider-train --bin spider-train-r5; then
  bin=target/release/spider-train-r5
  for name in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do run "preflight-$name" "$bin" preflight --species "$name" || true; done
  if [[ $# -ge 1 ]]; then
    source_commit=$(sed -n 's/^commit=//p' "$1" | head -n 1)
    cfg=(--species phidippus_regius --warm-start "$1" --source-commit "$source_commit" --population 4 --episodes-per-candidate 4 --validation-episodes 4 --finalists 2 --seconds 2 --generations 1)
    run serial env SPIDER_TRAIN_THREADS=1 "$bin" train "${cfg[@]}" --checkpoint "$out/serial.txt" || true
    run parallel env SPIDER_TRAIN_THREADS=4 "$bin" train "${cfg[@]}" --checkpoint "$out/parallel.txt" || true
    run deterministic cmp "$out/serial.txt" "$out/parallel.txt" || true
  fi
fi
exit "$failed"
