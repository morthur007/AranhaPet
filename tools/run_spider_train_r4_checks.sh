#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-r4-checks-XXXXXX)")
finish() { tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"; echo "ARCHIVE=$out.tar.gz"; }
trap finish EXIT
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; } > "$out/provenance.txt"
failed=0
run() { local name=$1; shift; if "$@" 2>&1 | tee "$out/$name.log"; then echo "$name=PASS" | tee -a "$out/status.txt"; else echo "$name=FAIL" | tee -a "$out/status.txt"; failed=1; return 1; fi; }
run fmt cargo fmt --all -- --check || true
run core cargo test --locked -p spider-core || true
run train cargo test --locked -p spider-train || true
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings || true
if run build cargo build --release --locked -p spider-train --bin spider-train-r4; then
    bin=target/release/spider-train-r4
    for s in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do
        run "bench-$s" "$bin" bench --species "$s" --episodes 32 --ticks 600 --fraction 0.3 || true
        run "eval-$s" "$bin" eval --species "$s" --episodes 4 --ticks 180 --fraction 0.3 || true
    done
    cfg=(--species phidippus_regius --seed 123 --ticks 60 --population 4 --episodes-per-candidate 2 --validation-episodes 4 --finalists 2)
    run continuous "$bin" train "${cfg[@]}" --generations 2 --checkpoint "$out/continuous.txt" || true
    if run split "$bin" train "${cfg[@]}" --generations 1 --checkpoint "$out/split.txt"; then
        run resume "$bin" train --species phidippus_regius --resume --generations 1 --checkpoint "$out/split.txt" || true
    fi
    run deterministic cmp "$out/continuous.txt" "$out/split.txt" || true
    run trace "$bin" trace --species phidippus_regius --episode-seed 6156792880408411024 --ticks 180 --fraction 0.5 --out "$out/trace.tsv" || true
fi
exit "$failed"
