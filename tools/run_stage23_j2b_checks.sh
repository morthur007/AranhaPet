#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p artifacts
out="$(mktemp -d "$PWD/artifacts/stage23-j2b-XXXXXX")"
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
        tail -40 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run j1 cargo test --locked -p spider-bridge --test jump_j1
run j2a cargo test --locked -p spider-bridge --example jump_range
run spring_core cargo test --locked -p spider-core biomechanics::jump::dynamics::tests
run spring_bridge cargo test --locked -p spider-bridge --example jump_spring
run spring cargo run --release --locked -p spider-bridge --example jump_spring -- "$out/replay"
shopt -s nullglob
for trace in "$out"/replay/*/poses.jsonl; do
    name="$(basename "$(dirname "$trace")")"
    run "viewer-$name" python3 tools/spatial_viewer/build.py "$trace" "$out/$name.html"
done
if ((failed)); then
    echo 'status=J2B_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=J2B_DYNAMIC_SAMPLED_PENDING_REVIEW' | tee -a "$out/status.txt"
