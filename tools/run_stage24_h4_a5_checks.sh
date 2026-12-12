#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
prefix=stage24-h4-a5
if [[ -n ${ARANHAPET_H4_A5_SPEED_PROFILE:-} ]]; then
    case "$ARANHAPET_H4_A5_SPEED_PROFILE" in
        strict|expanded) ;;
        *) echo "invalid A5 speed profile" >&2; exit 2 ;;
    esac
    export ARANHAPET_H4_A5_SPEED_PROFILE
    prefix=stage24-h4-a5-speed
fi
out=$(realpath "$(mktemp -d "artifacts/$prefix-XXXXXX")")
echo "ARTIFACTS=$out"
export ARANHAPET_H4_A5_REVISION
ARANHAPET_H4_A5_REVISION=$(git rev-parse HEAD)
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 ARANHAPET_H4_A5=1
unset ARANHAPET_H4_A3 ARANHAPET_H4_A3B ARANHAPET_H4_BRAKE_BOUNDARY
# Reproduce the passing independent-brake A4 experiment, not the old
# symmetric default. An explicit user override is recorded and respected.
export ARANHAPET_H4_BRAKE_TICKS="${ARANHAPET_H4_BRAKE_TICKS:-5}"
export ARANHAPET_H4_A5_POPULATION="${ARANHAPET_H4_A5_POPULATION:-24}"
export ARANHAPET_H4_A5_GENERATIONS="${ARANHAPET_H4_A5_GENERATIONS:-16}"
# An explicit previous artifact directory enables a wolf-only retry.
# The previous non-wolf results are reused, not relabeled as new tests.
unset ARANHAPET_H4_A5_WOLF_ONLY
reuse="${ARANHAPET_H4_A5_REUSE_APPROVED:-}"
if [[ -n "$reuse" ]]; then
    if [[ -z ${ARANHAPET_H4_A5_SPEED_PROFILE:-} ]]; then
        echo "reuse requires strict or expanded speed profile" >&2
        exit 2
    fi
    reuse=$(realpath "$reuse")
    export ARANHAPET_H4_A5_REUSE_APPROVED="$reuse"
    export ARANHAPET_H4_A5_WOLF_ONLY=1
    export ARANHAPET_H4_A5_AUDIT="${ARANHAPET_H4_A5_AUDIT:-12}"
    (cd "$reuse" && sha256sum --check --quiet SHA256SUMS)
else
    export ARANHAPET_H4_A5_AUDIT="${ARANHAPET_H4_A5_AUDIT:-4}"
fi
{
    git rev-parse HEAD
    git status --short
    rustc -V
    cargo -V
    uname -a
    env | LC_ALL=C sort | grep '^ARANHAPET_H4_'
} > "$out/metadata.txt"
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
        tail -30 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run core cargo test --locked -p spider-core
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run release cargo build --release --locked -p spider-bridge --example research_motion_probe
if ((failed)); then
    echo 'status=H4_A5_CODE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A5_CODE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
# Rust writes one row per generation, even while the dynamic log is
# redirected. No training or parameter selection occurs in Python.
if [[ -n "$reuse" ]]; then
    # Separate output tree so species() cannot overwrite reused evidence.
    run reuse python3 tools/h4_a5_report.py "$out" --reuse-approved "$reuse"
    if ((failed)); then
        echo 'status=H4_A5_REUSE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
        exit 1
    fi
    run dynamic target/release/examples/research_motion_probe "$out/wolf-execution" --h4-audit
    if [[ -d "$out/wolf-execution/trochosa_ruricola" ]]; then
        mv "$out/wolf-execution/trochosa_ruricola" "$out/"
    fi
    if [[ -f "$out/wolf-execution/a02-throughput.tsv" ]]; then
        mv "$out/wolf-execution/a02-throughput.tsv" "$out/"
    fi
else
    run dynamic target/release/examples/research_motion_probe "$out" --h4-audit
fi
run sampled_points python3 tools/h4_a5_report.py "$out" --check
if [[ -n ${ARANHAPET_H4_A5_SPEED_PROFILE:-} && -f "$out/a5-speed-scorecard.tsv" ]]; then
    run target_speeds python3 tools/h4_a5_report.py "$out" --targets
fi
run visual python3 tools/h4_a5_report.py "$out" --visual
# Content hashes for the actual selected presets, source patch and traces.
(
    cd "$out"
    find . -type f \( -name 'selected.ron' -o -name 'a5-selected.ron' -o -name 'certified.ron' -o -name 'walk.tsv' -o -name 'walk-window.tsv' -o -name 'local-changes.patch' -o -name 'metadata.txt' \) \
        -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum > SHA256SUMS
)
if ((failed)); then
    if [[ -n ${ARANHAPET_H4_A5_SPEED_PROFILE:-} ]]; then
        echo 'status=H4_A5_SPEED_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    else
        echo 'status=H4_A5_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    fi
    exit 1
fi
if [[ -n ${ARANHAPET_H4_A5_SPEED_PROFILE:-} ]]; then
    echo 'status=H4_A5_SPEED_TARGETS_SAMPLED_PENDING_A6_TRANSITIONS' | tee -a "$out/status.txt"
else
    echo 'status=H4_A5_SAMPLED_POINTS_PENDING_A6_TRANSITIONS' | tee -a "$out/status.txt"
fi
