#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/stage24-h4-a6-XXXXXX)")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates tools docs species)
failed=0
run() {
    local name=$1; shift
    echo "running $name"
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -15 "$out/$name.log"
        failed=1
    fi
}
run library_hashes bash -c 'cd species/gaits/a6 && sha256sum -c SHA256SUMS'
run fmt cargo fmt --all -- --check
run core cargo test --locked -p spider-core
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run release cargo build --release --locked -p spider-bridge --example research_motion_probe
if ((failed)); then
    echo 'status=H4_A6_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
unset ARANHAPET_H4_A5 ARANHAPET_H4_A5_WOLF_ONLY ARANHAPET_H4_A5_SPEED_PROFILE ARANHAPET_H4_A5_REUSE_APPROVED
unset ARANHAPET_H4_A3 ARANHAPET_H4_A3B ARANHAPET_H4_BRAKE_BOUNDARY ARANHAPET_H4_BRAKE_TICKS
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 ARANHAPET_H4_A6=1
run dynamic target/release/examples/research_motion_probe "$out" --h4-audit
run transitions python3 tools/h4_a6_report.py "$out"
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A6_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_A6_SAMPLED_TRANSITIONS_PASS' | tee -a "$out/status.txt"
