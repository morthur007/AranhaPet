#!/usr/bin/env bash
# Run the focused dense motor gate, paired exploratory grid, and full integrated suite.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
[[ ! -f "$HOME/.cargo/env" ]] || source "$HOME/.cargo/env"
STRIDE="${1:-10}"
if [[ ! "$STRIDE" =~ ^[1-9][0-9]*$ ]] || (( STRIDE > 120 || 120 % STRIDE != 0 )); then
    echo 'stride must be a positive divisor of 120' >&2; exit 2
fi
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage3-closure-$(date +%Y%m%d-%H%M%S)-XXXXXX")"
mkdir -p "$OUT/paired" "$OUT/motor"
STATUS=0
run_step() {
    local name="$1"; shift
    printf '\n=== %s ===\n' "$name"
    "$@" 2>&1 | tee "$OUT/$name.log"
    local code=${PIPESTATUS[0]}
    echo "$name=$code" >> "$OUT/status.txt"
    if (( code != 0 )); then STATUS=1; fi
    return "$code"
}
{
    echo "git_head=$(git rev-parse HEAD)"
    echo "git_status=$(git status --short | tr '\n' ';')"
    echo "rustc=$(rustc --version)"
    echo "motor_stride=$STRIDE"
    echo "paired_stride=30"
} > "$OUT/metadata.txt"
run_step python env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p 'test_*probe*.py' || true
if run_step paired cargo run --release --locked -p spider-world --example turn_probe -- "$OUT/paired" 30; then
    run_step paired_report python3 tools/turn_probe_report.py "$OUT/paired" --stride 30 || true
fi
if run_step motor cargo run --release --locked -p spider-world --example motor_probe -- "$OUT/motor" "$STRIDE"; then
    run_step motor_report python3 tools/check_motor_probe.py "$OUT/motor" --stride "$STRIDE" || true
fi
run_step integrated bash tools/run_stage3_checks.sh || true
RUN_DIR="$(sed -n 's/^ARTEFATOS: //p' "$OUT/integrated.log" | tail -n 1)"
if [[ "$RUN_DIR" == "$ROOT"/artifacts/stage3-run-* && -d "$RUN_DIR" ]]; then
    if run_step copy_integrated cp -a "$RUN_DIR" "$OUT/integrated"; then
        run_step world_gate python3 tools/check_motor_probe.py "$OUT/motor" --stride "$STRIDE" --world "$OUT/integrated/render/scenarios/scenario-summary.csv" || true
    fi
else
    echo 'integrated_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
if (( STATUS != 0 )); then
    echo 'status=FAIL' >> "$OUT/status.txt"
elif (( STRIDE == 1 )); then
    echo 'status=PASS_DENSE_SAMPLED' >> "$OUT/status.txt"
else
    echo 'status=PASS_SAMPLED_NOT_DENSE' >> "$OUT/status.txt"
fi
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
