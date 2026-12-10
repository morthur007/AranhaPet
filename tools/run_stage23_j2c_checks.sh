#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage23-j2c-XXXXXX)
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
        tail -60 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests cargo test --workspace --locked
run j2a cargo test --locked -p spider-bridge --example jump_range
run j2b cargo test --locked -p spider-bridge --example jump_spring
run active cargo run --release --locked -p spider-bridge --example jump_active -- "$out/replay"
if [[ -f "$out/replay/summary.txt" ]]; then
    for distance in 20 50 100; do
        for heading in 0 90; do
            id=d${distance}-h${heading}
            run "viewer-$id" python3 tools/spatial_viewer/build.py "$out/replay/$id/poses.jsonl" "$out/$id.html"
        done
    done
else
    failed=1
fi
if [[ $failed == 0 ]] && grep -qx 'status=PASS_ACTIVE_JUMP_SAMPLED' "$out/replay/summary.txt"; then
    echo 'status=J2C_ACTIVE_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
else
    echo 'status=J2C_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
