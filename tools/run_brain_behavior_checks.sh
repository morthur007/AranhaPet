#!/usr/bin/env bash
# B2: baseline + real motor behavioral assertions + independent trace gate.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo 'B2 requires a clean tracked worktree; commit formatting first.' >&2
    exit 2
fi
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage4-b2-XXXXXX")"
mkdir -p "$OUT/behavior"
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
run_step gate_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_brain_behavior_gate.py || true
run_step regression bash tools/run_brain_checks.sh || true
PREVIOUS="$(sed -n 's/^ARTIFACTS=//p' "$OUT/regression.log" | tail -n 1)"
if [[ "$PREVIOUS" == "$ROOT"/artifacts/stage4-brain-* && -d "$PREVIOUS" ]]; then
    run_step copy_regression cp -a "$PREVIOUS" "$OUT/regression" || true
else
    echo 'regression_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
# Check even when the Rust probe failed: partial traces and failure logs are valuable.
run_step behavior cargo run --release --locked -p spider-bridge --example brain_behavior_probe -- "$OUT/behavior" || true
run_step independent_gate python3 tools/check_brain_behavior.py "$OUT/behavior" || true
if ((STATUS==0)); then
    echo 'status=PASS_B2_BEHAVIOR_CANDIDATE_PENDING_ECOSYSTEM' | tee -a "$OUT/status.txt"
else
    echo 'status=FAIL' | tee -a "$OUT/status.txt"
fi
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
