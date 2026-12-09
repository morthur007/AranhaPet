#!/usr/bin/env bash
# Stage 4 behavioural candidate. Does not promote the candidate or alter goldens.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage4-brain-XXXXXX")"
mkdir -p "$OUT/brain"
STATUS=0
run_step() {
    local name="$1"; shift
    printf '\n=== %s ===\n' "$name"
    "$@" 2>&1 | tee "$OUT/$name.log"
    local code=${PIPESTATUS[0]}
    printf '%s=%s\n' "$name" "$code" >> "$OUT/status.txt"
    if (( code != 0 )); then STATUS=1; fi
    return "$code"
}
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$OUT/metadata.txt"
run_step registry python3 tools/spider-species selftest || true
# Full A0-A2.3 regressions include formatting, Clippy, workspace tests, scale,
# frozen 18+3 hashes, quality knee, run envelope and run navigation/fuzz.
run_step previous bash tools/run_stage4_checks.sh || true
PREVIOUS="$(sed -n 's/^ARTIFACTS=//p' "$OUT/previous.log" | head -n 1)"
if [[ "$PREVIOUS" == "$ROOT"/artifacts/stage4-* && -d "$PREVIOUS" && "$PREVIOUS" != "$OUT" ]]; then
    run_step copy_previous cp -a "$PREVIOUS" "$OUT/previous" || true
else
    echo 'previous_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
run_step brain cargo run --release --locked -p spider-bridge --example brain_probe -- "$OUT/brain" || true
run_step etogram python3 tools/brain_etogram.py "$OUT/brain" || true
if (( STATUS == 0 )); then
    echo 'status=PASS_BRAIN_CANDIDATE_NOT_FULL_STAGE4' | tee -a "$OUT/status.txt"
else
    echo 'status=FAIL' | tee -a "$OUT/status.txt"
fi
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
