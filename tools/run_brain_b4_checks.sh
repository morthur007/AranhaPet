#!/usr/bin/env bash
# B4a: retain all B3 regressions, measure primitives, and run real ecological soak.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
SECONDS_ARG="${1:-3600}"
SEED="${2:-17}"
if [[ ! "$SECONDS_ARG" =~ ^[1-9][0-9]*$ || ! "$SEED" =~ ^[0-9]+$ ]] || (( SECONDS_ARG > 3600 )); then
    echo 'usage: run_brain_b4_checks.sh [seconds=3600] [seed=17]' >&2; exit 2
fi
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo 'Commit changes and formatting before certification.' >&2; exit 2
fi
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage4-b4-XXXXXX")"
mkdir -p "$OUT/soak"
STATUS=0
run_step() {
    local name="$1"; shift
    printf '\n=== %s ===\n' "$name"
    "$@" 2>&1 | tee "$OUT/$name.log"
    local code=${PIPESTATUS[0]}
    printf '%s=%s\n' "$name" "$code" >> "$OUT/status.txt"
    if ((code != 0)); then STATUS=1; fi
    return "$code"
}
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; echo "seconds=$SECONDS_ARG"; echo "seed=$SEED"; } > "$OUT/metadata.txt"
run_step gate_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_brain_b4_gate.py || true
run_step b3 bash tools/run_brain_b3_checks.sh || true
PREVIOUS="$(sed -n 's/^ARTIFACTS=//p' "$OUT/b3.log" | tail -n 1)"
if [[ "$PREVIOUS" == "$ROOT"/artifacts/stage4-b3-* && -d "$PREVIOUS" ]]; then
    run_step copy_b3 cp -a "$PREVIOUS" "$OUT/b3" || true
else
    echo 'b3_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
run_step motor_model cargo run --release --locked -p spider-bridge --example motor_model_probe -- "$OUT/motor-model.csv" || true
run_step independent_model python3 tools/check_motor_model.py "$OUT/motor-model.csv" || true
run_step soak cargo run --release --locked -p spider-bridge --example eco_soak -- "$OUT/soak" "$SECONDS_ARG" "$SEED" || true
run_step independent_soak python3 tools/check_brain_soak.py "$OUT/soak" --seconds "$SECONDS_ARG" || true
if ((STATUS!=0)); then
    echo 'status=FAIL' | tee -a "$OUT/status.txt"
elif ((SECONDS_ARG==3600)); then
    echo 'status=PASS_B4A_REAL_SOAK_AND_PRIMITIVES_PENDING_ABSTRACT_24H' | tee -a "$OUT/status.txt"
else
    echo 'status=PASS_B4A_SHORT_DIAGNOSTIC_NOT_CERTIFIED' | tee -a "$OUT/status.txt"
fi
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
