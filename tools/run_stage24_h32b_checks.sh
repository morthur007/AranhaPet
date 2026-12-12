#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h32b-XXXXXX)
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
run static cargo test --locked -p spider-bridge --test research_rig -- --nocapture
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
# Do NOT short circuit on dynamic rejection. Produce all available replays.
run dynamic cargo run --release --locked -p spider-bridge --example research_motion_probe -- "$out" --h32b
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H3_2B_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H3_2B_WAVE_SAMPLED_PENDING_VISUAL_REVIEW' | tee -a "$out/status.txt"
