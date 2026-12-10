#!/usr/bin/env bash
# B4a resumed on spatial+jump. No legacy planar MotorModel promotion.
set -uo pipefail
cd "$(dirname "$0")/.."
seconds=${1:-120}; seed=${2:-17}; cost=${3:-1.0}
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then echo 'commit tracked changes first' >&2; exit 2; fi
mkdir -p artifacts
out=$(mktemp -d "$PWD/artifacts/stage4-resume-XXXXXX")
mkdir -p "$out/zero" "$out/cost"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; printf 'seconds=%s seed=%s cost=%s\n' "$seconds" "$seed" "$cost"; } > "$out/metadata.txt"
failed=0
run(){ local name=$1; shift; if "$@" > "$out/$name.log" 2>&1; then echo "$name=PASS" | tee -a "$out/status.txt"; else echo "$name=FAIL" | tee -a "$out/status.txt"; tail -60 "$out/$name.log"; failed=1; fi; }
run fmt cargo fmt --all -- --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
run j2d cargo test --locked -p spider-bridge --test jump_behavior
run gate_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_brain_resume_gate.py
run baseline cargo run --release --locked -p spider-bridge --example brain_resume -- "$out/zero" "$seconds" "$seed" 0
run candidate cargo run --release --locked -p spider-bridge --example brain_resume -- "$out/cost" "$seconds" "$seed" "$cost"
run baseline_gate python3 tools/check_brain_resume.py "$out/zero" "$seconds" "$seed" 0
run candidate_gate python3 tools/check_brain_resume.py "$out/cost" "$seconds" "$seed" "$cost"
if ((failed)); then status=FAIL; elif [[ "$seconds" == 3600 ]]; then status=PASS_RESUME_REAL_SOAK_SAMPLED_PENDING_REVIEW; else status=PASS_RESUME_DIAGNOSTIC_NOT_FULL_SOAK; fi
printf 'status=%s\nARTIFACTS=%s\n' "$status" "$out" | tee -a "$out/status.txt"
exit "$failed"
