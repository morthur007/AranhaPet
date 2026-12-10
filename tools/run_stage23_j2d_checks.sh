#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage23-j2d-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; } > "$out/metadata.txt"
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
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests cargo test --workspace --locked
run j2a cargo test --locked -p spider-bridge --example jump_range
run j2b cargo test --locked -p spider-bridge --example jump_spring
run behavior cargo test --locked -p spider-bridge --test jump_behavior
run pilot cargo run --release --locked -p spider-bridge --example jump_ecology -- "$out/pilot" "${1:-120}"
if [[ $failed == 0 ]] && grep -qx 'status=PASS_JUMP_ECOLOGY_PAIRED_SAMPLED' "$out/pilot/summary.txt"; then
    echo 'status=J2D_BEHAVIOR_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
else
    echo 'status=J2D_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
