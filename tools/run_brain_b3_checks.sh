#!/usr/bin/env bash
# Real B2 contracts, frozen regressions, and autonomous B3 paired pilot.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo 'Commit changes and formatting before certification.' >&2; exit 2
fi
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage4-b3-XXXXXX")"
mkdir -p "$OUT/ecology"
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
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$OUT/metadata.txt"
run_step eco_gate_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_eco_gate.py || true
run_step b2 bash tools/run_brain_behavior_checks.sh || true
PREVIOUS="$(sed -n 's/^ARTIFACTS=//p' "$OUT/b2.log" | tail -n 1)"
if [[ "$PREVIOUS" == "$ROOT"/artifacts/stage4-b2-* && -d "$PREVIOUS" ]]; then
    run_step copy_b2 cp -a "$PREVIOUS" "$OUT/b2" || true
else
    echo 'b2_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
# Run the pilot diagnostically even if B2 fails, but never promote on failure.
run_step ecology cargo run --release --locked -p spider-bridge --example eco_probe -- "$OUT/ecology" || true
run_step independent_ecology python3 tools/check_eco_pilot.py "$OUT/ecology" || true
if ((STATUS==0)); then
    echo 'status=PASS_B3_ECO_PILOT_PENDING_SOAK' | tee -a "$OUT/status.txt"
else
    echo 'status=FAIL' | tee -a "$OUT/status.txt"
fi
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
