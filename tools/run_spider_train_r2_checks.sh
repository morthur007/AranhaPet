#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/spider-train-r2-XXXXXX)")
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
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings || true
if run build cargo build --release --locked -p spider-train --bin spider-train-r2; then
    bin=target/release/spider-train-r2
    cfg=(--species phidippus_regius --seed 123 --ticks 120 --population 4 --episodes-per-candidate 2 --validation-episodes 4)
    run continuous "$bin" train "${cfg[@]}" --generations 3 --checkpoint "$out/continuous.txt" || true
    if run split "$bin" train "${cfg[@]}" --generations 2 --checkpoint "$out/split.txt"; then
        run resume "$bin" train --species phidippus_regius --resume --generations 1 --checkpoint "$out/split.txt" || true
    fi
    run deterministic cmp "$out/continuous.txt" "$out/split.txt" || true
    run eval "$bin" eval --species phidippus_regius --episodes 8 --ticks 600 --fraction 0.3 --checkpoint "$out/continuous.best.txt" || true
fi
archive="$out.tar.gz"
tar -czf "$archive" -C "$(dirname "$out")" "$(basename "$out")"
echo "ARCHIVE=$archive"
exit "$failed"
