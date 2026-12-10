#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p artifacts
out="$(mktemp -d "$PWD/artifacts/stage23-j2a-XXXXXX")"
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
run tests cargo test --locked -p spider-bridge --example jump_range
run range cargo run --release --locked -p spider-bridge --example jump_range -- "$out/replay"
shopt -s nullglob
for trace in "$out"/replay/*/poses.jsonl; do
    name="$(basename "$(dirname "$trace")")"
    run "viewer-$name" python3 tools/spatial_viewer/build.py "$trace" "$out/$name.html"
done
if ((failed)); then
    echo 'status=J2A_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=J2A_RANGE_DIAGNOSTIC_PENDING_REVIEW' | tee -a "$out/status.txt"
