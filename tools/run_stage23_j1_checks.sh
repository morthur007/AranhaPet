#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p artifacts
out="$(mktemp -d "$PWD/artifacts/stage23-j1-XXXXXX")"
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
run tests cargo test --locked -p spider-bridge --test jump_j1
run probe cargo run --release --locked -p spider-bridge --example jump_probe -- "$out/replay"
if [[ -d "$out/replay" ]]; then
    shopt -s nullglob
    for trace in "$out"/replay/*/poses.jsonl; do
        case_name="$(basename "$(dirname "$trace")")"
        run "viewer-$case_name" python3 tools/spatial_viewer/build.py "$trace" "$out/$case_name.html"
    done
fi
if ((failed)); then
    echo 'status=J1_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=J1_OFFLINE_PENDING_REVIEW' | tee -a "$out/status.txt"
