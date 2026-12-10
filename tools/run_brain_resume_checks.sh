#!/usr/bin/env bash
# B4a resumed on spatial+jump. Short feedback loops, explicit full certification.
set -uo pipefail
cd "$(dirname "$0")/.."
seconds=${1:-120}; seed=${2:-17}; cost=${3:-1.0}
# Preserve original 3600-second invocation as the complete certification.
if [[ "$seconds" == 3600 ]]; then default_profile=full; else default_profile=quick; fi
profile=${4:-$default_profile}
if [[ "$profile" == hunt ]]; then default_strategy=deliberate; else default_strategy=legacy; fi
strategy=${5:-$default_strategy}
if [[ ! "$seconds" =~ ^[1-9][0-9]{0,3}$ ]] || ((seconds>3600)) || [[ ! "$profile" =~ ^(quick|ablation|full|hunt)$ ]] || [[ "$profile" == full && "$seconds" != 3600 ]] || [[ ! "$strategy" =~ ^(legacy|deliberate)$ ]] || [[ "$profile" == hunt && "$strategy" != deliberate ]]; then
    echo 'usage: run_brain_resume_checks.sh [seconds=120] [seed=17] [cost=1] [quick|ablation|full|hunt] [legacy|deliberate]; full requires 3600 seconds; hunt compares deliberate and legacy at equal cost' >&2; exit 2
fi
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then echo 'commit tracked changes first' >&2; exit 2; fi
mkdir -p artifacts
out=$(mktemp -d "$PWD/artifacts/stage4-resume-XXXXXX")
mkdir -p "$out/cost"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; printf 'seconds=%s seed=%s cost=%s profile=%s strategy=%s\n' "$seconds" "$seed" "$cost" "$profile" "$strategy"; } > "$out/metadata.txt"
failed=0
run(){ local name=$1; shift; if "$@" > "$out/$name.log" 2>&1; then echo "$name=PASS" | tee -a "$out/status.txt"; else echo "$name=FAIL" | tee -a "$out/status.txt"; tail -60 "$out/$name.log"; failed=1; fi; }
finish(){ printf 'status=%s\nARTIFACTS=%s\n' "$1" "$out" | tee -a "$out/status.txt"; exit "$failed"; }
run fmt cargo fmt --all -- --check
run gate_tests env PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools -p test_brain_resume_gate.py
if [[ "$profile" == full ]]; then
    run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
    # The workspace test suite already includes jump_behavior.
    run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
    echo 'j2d=INCLUDED_IN_WORKSPACE_TESTS' | tee -a "$out/status.txt"
else
    run clippy cargo clippy -p spider-brain -p spider-bridge --all-targets --locked -- -D warnings
    run brain_tests cargo test --locked -p spider-brain
    run j2d cargo test --locked -p spider-bridge --test jump_behavior
fi
# Do not spend minutes/hours simulating if compile or unit gates failed.
if ((failed)); then finish FAIL_FAST_CHECKS; fi
# Build once, reuse binary for both arms. Each execution still has its own
# pair of independent hosts and all original physical assertions.
run build cargo build --release --locked -p spider-bridge --example brain_resume
if ((failed)); then finish FAIL_BUILD; fi
# Respect CARGO_TARGET_DIR or .cargo/config.toml, not a hard-coded target path.
if ! binary=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c 'import json,sys; from pathlib import Path; print(Path(json.load(sys.stdin)["target_directory"])/"release/examples/brain_resume")'); then
    failed=1; finish FAIL_BUILD_PATH
fi
run candidate "$binary" "$out/cost" "$seconds" "$seed" "$cost" "$strategy"
run candidate_gate python3 tools/check_brain_resume.py "$out/cost" "$seconds" "$seed" "$cost"
if [[ "$profile" != quick ]]; then
    # Candidate first so a failed gate cannot waste time on a reference arm.
    if ((failed)); then finish FAIL_CANDIDATE_BASELINE_SKIPPED; fi
    if [[ "$profile" == hunt ]]; then
        mkdir -p "$out/legacy"
        run baseline "$binary" "$out/legacy" "$seconds" "$seed" "$cost" legacy
        run baseline_gate python3 tools/check_brain_resume.py "$out/legacy" "$seconds" "$seed" "$cost"
    else
        mkdir -p "$out/zero"
        run baseline "$binary" "$out/zero" "$seconds" "$seed" 0 "$strategy"
        run baseline_gate python3 tools/check_brain_resume.py "$out/zero" "$seconds" "$seed" 0
    fi
else
    echo 'baseline=SKIPPED_QUICK_PROFILE' | tee -a "$out/status.txt"
fi
if ((failed)); then finish FAIL; elif [[ "$profile" == full ]]; then finish PASS_RESUME_REAL_SOAK_SAMPLED_PENDING_REVIEW; elif [[ "$profile" == hunt ]]; then finish PASS_B4B_HUNT_ABLATION_PENDING_REVIEW; elif [[ "$profile" == ablation ]]; then finish PASS_RESUME_DIAGNOSTIC_NOT_FULL_SOAK; else finish PASS_RESUME_QUICK_NOT_FULL_SOAK; fi
