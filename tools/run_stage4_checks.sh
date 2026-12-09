#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
mkdir -p artifacts
out="$(mktemp -d "$root/artifacts/stage4-XXXXXX")"
printf 'ARTIFACTS=%s\n' "$out"
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$out/metadata.txt"

run_gate() {
    local name="$1"
    shift
    if "$@" > "$out/$name.log" 2>&1; then
        printf '%s=PASS\n' "$name" | tee -a "$out/status.txt"
    else
        printf '%s=FAIL\n' "$name" | tee -a "$out/status.txt"
        tail -40 "$out/$name.log"
        exit 1
    fi
}

run_gate fmt cargo fmt --all -- --check
run_gate clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run_gate tests env PROPTEST_CASES=10000 cargo test --workspace --locked
run_gate runtime cargo run --release --locked -p spider-runtime -- suite scenarios/world \
    --species species/generic.ron --out "$out/suite" --fuzz-ticks 10000 \
    --seeds 1,1592598566,464367618
run_gate golden python3 tools/check_stage31_baseline.py --world "$out/suite/scenario-summary.csv"
run_gate scale cargo run --release --locked -p spider-bridge --example scale_probe -- "$out/bridge"

cargo run --release --locked -p spider-runtime --example run_probe -- --quality \
    > "$out/quality.csv" 2> "$out/quality.log" || {
    echo 'status=QUALITY_PROBE_FAILED' | tee -a "$out/status.txt"
    exit 1
}
probe_status=0
cargo run --release --locked -p spider-runtime --example run_probe \
    > "$out/run-envelope.csv" 2> "$out/run-envelope.log" || probe_status=$?
python3 tools/summarize_run.py "$out/run-envelope.csv" > "$out/run-tables.csv"
if ((probe_status == 2)); then
    printf 'status=RUN_BLOCKED_MOVING_SAMPLE\n' | tee -a "$out/status.txt"
    tail -1 "$out/run-envelope.log"
    exit 2
fi
if ((probe_status != 0)); then
    printf 'status=RUN_PROBE_ERROR\n' | tee -a "$out/status.txt"
    tail -40 "$out/run-envelope.log"
    exit 1
fi
nav_status=0
cargo run --release --locked -p spider-runtime --example run_navigation \
    > "$out/run-navigation.csv" 2> "$out/run-navigation.log" || nav_status=$?
case "$nav_status" in
    0) status=PASS_SAMPLED_PENDING_REVIEW ;;
    2) status=RUN_BLOCKED_NAVIGATION ;;
    *) status=NAVIGATION_PROBE_ERROR ;;
esac
printf 'status=%s\n' "$status" | tee -a "$out/status.txt"
exit "$nav_status"
