#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
mkdir -p artifacts
out="$(mktemp -d "$root/artifacts/stage22-b2-XXXXXX")"
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/metadata.txt"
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
run calibration cargo run --release --locked -p spider-bridge --example biomechanics_calibrate -- "$out/calibration"
run world cargo run --release --locked -p spider-bridge --example biomechanics_world -- "$out/world" "${1:-10000}" "${2:-rail_corner_smooth}" "${@:3}"
trace="$out/world/${2:-rail_corner_smooth}/poses.jsonl"
if [[ -s "$trace" ]]; then
    run viewer python3 tools/spatial_viewer/build.py "$trace" "$out/viewer.html"
else
    echo 'viewer=NO_TRACE' | tee -a "$out/status.txt"; failed=1
fi
if ((failed)); then
    echo 'status=B2_REVIEW_REQUIRED' | tee -a "$out/status.txt"; exit 1
fi
echo 'status=B2_EXECUTED_PENDING_REVIEW' | tee -a "$out/status.txt"
