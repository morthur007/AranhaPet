#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h4-audit-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
# Include new files even before git add; diff --no-index returns 1 for differences.
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates/spider-bridge/examples/ground_envelope crates/spider-bridge/examples/walk_windows tools/run_stage24_h4_audit_checks.sh docs/ESTAGIO_H4_1_CADENCIA.md)
failed=0
run() {
    local name=$1; shift
    echo "running $name"
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -80 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
run core cargo test --locked -p spider-core
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run dynamic cargo run --release --locked -p spider-bridge --example research_motion_probe -- "$out" --h4-audit
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_1_AUDIT_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_1_BOUNDARY_AUDIT_SAMPLED_PENDING_VISUAL_REVIEW' | tee -a "$out/status.txt"
