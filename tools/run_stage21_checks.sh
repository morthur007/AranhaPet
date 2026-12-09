#!/usr/bin/env bash
# Usage: bash tools/run_stage21_checks.sh [stride]
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
[[ ! -f "$HOME/.cargo/env" ]] || source "$HOME/.cargo/env"
STRIDE="${1:-10}"
OUT="$ROOT/artifacts/stage21-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$OUT"
STATUS=0
run_step() {
    local name="$1"
    shift
    printf '\n=== %s ===\n' "$name"
    "$@" 2>&1 | tee "$OUT/$name.log"
    local code=${PIPESTATUS[0]}
    printf '%s=%s\n' "$name" "$code" >> "$OUT/status.txt"
    if (( code != 0 )); then STATUS=1; fi
    return "$code"
}
{
    echo "git_head=$(git rev-parse HEAD)"
    echo "git_status=$(git status --short | tr '\n' ';')"
    echo "rustc=$(rustc --version)"
    echo "stride=$STRIDE"
} > "$OUT/metadata.txt"
run_step fmt cargo fmt --all -- --check || true
run_step clippy cargo clippy --workspace --all-targets --locked -- -D warnings || true
run_step tests env PROPTEST_CASES=10000 cargo test --workspace --locked || true
run_step report_tests python3 -m unittest discover -s tools -p test_turn_probe_report.py || true
if run_step probe cargo run --release --locked -p spider-world --example turn_probe -- "$OUT" "$STRIDE"; then
    run_step report python3 tools/turn_probe_report.py "$OUT" --stride "$STRIDE" || true
fi
# A visual failure is independent of a mechanical result; keep the CSV.
for mode in legacy settled preferred precise strict; do
    for dir in cw ccw; do
        for kind in timeline trail strip contact; do
            for ext in svg png; do
                if [[ ! -s "$OUT/${mode}_${dir}_${kind}.${ext}" ]]; then
                    echo "missing_visual=${mode}_${dir}_${kind}.${ext}" >> "$OUT/status.txt"
                    STATUS=1
                fi
            done
        done
    done
done
printf 'status=%s\n' "$([[ "$STATUS" -eq 0 ]] && echo PASS || echo FAIL)" >> "$OUT/status.txt"
printf '\nARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
