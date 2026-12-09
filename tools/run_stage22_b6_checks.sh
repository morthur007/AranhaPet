#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
mkdir -p artifacts
out="$(mktemp -d "$root/artifacts/stage22-b6-XXXXXX")"
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/metadata.txt"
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
run active cargo run --release --locked -p spider-bridge --example biomechanics_b5 -- "$out/active" "${1:-10000}"
run hosts cargo run --release --locked -p spider-bridge --example biomechanics_b6 -- "$out/hosts" "${2:-3600}"
if ((failed)); then
    echo 'status=B6_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
if grep -qx 'status=PASS_ACTIVE_SAMPLED_PENDING_REVIEW' "$out/active/summary.txt" && grep -qx 'status=PASS_PAIRED_HOSTS_SAMPLED' "$out/hosts/summary.txt"; then
    echo 'status=B6_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
else
    echo 'status=B6_DIAGNOSTIC_ONLY' | tee -a "$out/status.txt"
fi
