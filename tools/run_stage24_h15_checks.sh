#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
seconds=${1:-3600}
seed=${2:-17}
[[ $seconds =~ ^[1-9][0-9]*$ ]] && ((seconds <= 3600)) || { echo 'seconds must be 1..3600' >&2; exit 2; }
[[ $seed =~ ^[0-9]+$ ]] || { echo 'seed must be unsigned' >&2; exit 2; }
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h15-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; echo "seconds=$seconds seed=$seed"; } > "$out/metadata.txt"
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
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
run mechanical cargo test --locked -p spider-bridge --test h1_regression -- --nocapture
run jump_compat cargo test --locked -p spider-bridge --test h1_jump_compat -- --nocapture
if ((failed)); then
    echo 'status=H1_5_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
# Release profile is explicitly recorded; do not mix debug and release timings.
run pilot cargo run --release --locked -p spider-bridge --example h1_continuous_soak -- "$out" "$seconds" "$seed"
run visual python3 tools/h1_visual.py "$out"
if ((failed)); then
    echo 'status=H1_5_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
if ((seconds < 3600)); then
    echo 'status=H1_5_DIAGNOSTIC_ONLY' | tee -a "$out/status.txt"
else
    # Performance and natural captures are coverage evidence for manual review.
    # They do not weaken any physical gate or certify H5 performance.
    grep -hE '^p99_|^captures=' "$out"/*-summary.txt | tee -a "$out/status.txt"
    echo 'status=H1_5_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
fi
