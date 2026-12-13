#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-r3-checks-XXXXXX)")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
failed=0
run() {
    local name=$1; shift
    if "$@" 2>&1 | tee "$out/$name.log"; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        failed=1
        return 1
    fi
}
run fmt cargo fmt --all -- --check || true
run tests cargo test --locked -p spider-train || true
run core cargo test --locked -p spider-core || true
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings || true
if run build cargo build --release --locked -p spider-train --bin spider-train-r3; then
    bin=target/release/spider-train-r3
    cfg=(--species phidippus_regius --seed 123 --ticks 90 --population 8 --episodes-per-candidate 2 --validation-episodes 4 --finalists 2)
    run continuous "$bin" train "${cfg[@]}" --generations 3 --checkpoint "$out/continuous.txt" || true
    if run split "$bin" train "${cfg[@]}" --generations 2 --checkpoint "$out/split.txt"; then
        run resume "$bin" train --species phidippus_regius --resume --generations 1 --checkpoint "$out/split.txt" || true
    fi
    run deterministic cmp "$out/continuous.txt" "$out/split.txt" || true
    if run audit "$bin" audit --species phidippus_regius --seed 54321 --episodes 8 --replays 4 --ticks 180 --fraction 0.5 --checkpoint "$out/continuous.best.txt" --out "$out/audit"; then
        run html python3 tools/es_audit_html.py "$out/audit" || true
    fi
fi
tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"
echo "ARCHIVE=$out.tar.gz"
exit "$failed"
