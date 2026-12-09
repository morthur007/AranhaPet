#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
mkdir -p artifacts
out="$(mktemp -d "$root/artifacts/stage22-b4-XXXXXX")"
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/metadata.txt"
# Preserve the exact local formatting/fix delta as review evidence.
git diff HEAD --binary > "$out/local-changes.patch"
failed=0
run() {
    local name="$1"; shift
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -30 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
run viewer_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools/spatial_viewer
record="${2:-curve-cw}"
run comparison cargo run --release --locked -p spider-bridge --example biomechanics_b4 -- "$out/comparison" "${1:-10000}" "$record"
run viewer env PYTHONDONTWRITEBYTECODE=1 python3 tools/spatial_viewer/compare_compact.py "$out/comparison/$record" "$out/viewer"
if ((failed)); then
    echo 'status=B4_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
# Do not promote a short diagnostic or a result awaiting visual review.
if grep -qx 'status=PASS_COMPACT_SAMPLED_PENDING_REVIEW' "$out/comparison/summary.txt"; then
    echo 'status=B4_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
else
    echo 'status=B4_DIAGNOSTIC_ONLY' | tee -a "$out/status.txt"
fi
