#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h21b-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
failed=0
run() {
    local name=$1; shift
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -80 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run rig cargo test --locked -p spider-bridge --test research_rig -- --nocapture
run visual cargo run --locked -p spider-bridge --example research_rig_probe -- "$out"
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H2_1B_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H2_1B_STATIC_PENDING_REVIEW' | tee -a "$out/status.txt"
