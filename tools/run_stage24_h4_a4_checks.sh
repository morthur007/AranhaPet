#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(realpath "$(mktemp -d artifacts/stage24-h4-a4-XXXXXX)")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates tools docs)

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

run fmt cargo fmt --all -- --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
run release cargo build --release --locked -p spider-bridge --example research_motion_probe
if ((failed)); then exit 1; fi
run analytic_benchmark cargo test --release --locked -p spider-core benchmark_body_reach -- --ignored --nocapture
probe=target/release/examples/research_motion_probe
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1
unset ARANHAPET_H4_A4 ARANHAPET_H4_A3B ARANHAPET_H4_A3
run reference /usr/bin/time -f '%e' -o "$out/reference.seconds" env ARANHAPET_H4_A3B=1 "$probe" "$out/reference" --h4-audit
export ARANHAPET_H4_A4=1
run transitions /usr/bin/time -f '%e' -o "$out/transitions.seconds" env ARANHAPET_H4_A3B=1 "$probe" "$out/transitions" --h4-audit
run matrix "$probe" "$out/matrix" --h4-audit
run scorecard env PYTHONDONTWRITEBYTECODE=1 python3 tools/h4_a4_scorecard.py "$out"
run workspace python3 tools/h32b_workspace.py "$out/transitions"
run visual python3 tools/h24_replay.py "$out/transitions"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A4_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_A4_SAMPLED_PASS' | tee -a "$out/status.txt"
