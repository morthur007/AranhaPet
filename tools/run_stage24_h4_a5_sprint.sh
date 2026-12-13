#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
name=${1:-all}
if [[ "$name" == all ]]; then
    failed=0
    for species in phidippus_regius latrodectus_occidentalis trochosa_ruricola; do
        bash "$0" "$species" || failed=1
    done
    exit "$failed"
fi
unset ARANHAPET_A5_CLOCK_120 ARANHAPET_A5_CLOCK_240
case "$name" in
    phidippus_regius|latrodectus_occidentalis) export ARANHAPET_A5_CLOCK_120=1 ;;
    trochosa_ruricola) export ARANHAPET_A5_CLOCK_240=1 ;;
    *) echo "unknown species: $name" >&2; exit 2 ;;
esac
export ARANHAPET_H4_A5_SPRINT="$name"
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 ARANHAPET_H4_A5=1
unset ARANHAPET_H4_A6 ARANHAPET_H4_A3 ARANHAPET_H4_A3B ARANHAPET_H4_BRAKE_BOUNDARY
unset ARANHAPET_H4_A5_ASCENDING ARANHAPET_H4_A5_ASCENDING_BRAKE
unset ARANHAPET_H4_A5_WOLF_ONLY ARANHAPET_H4_A5_REUSE_APPROVED ARANHAPET_H4_A5_SPEED_PROFILE
unset ARANHAPET_H4_BRAKE_TICKS
export ARANHAPET_H4_A5_POPULATION="${ARANHAPET_H4_A5_POPULATION:-48}"
export ARANHAPET_H4_A5_GENERATIONS="${ARANHAPET_H4_A5_GENERATIONS:-32}"
export ARANHAPET_H4_A5_AUDIT="${ARANHAPET_H4_A5_AUDIT:-12}"
export ARANHAPET_H4_A5_ACCEL_TIME_S="${ARANHAPET_H4_A5_ACCEL_TIME_S:-0.20}"
export ARANHAPET_H4_A5_REVISION=$(git rev-parse HEAD)
mkdir -p artifacts
out=$(realpath "$(mktemp -d "artifacts/stage24-h4-a5-sprint-$name-XXXXXX")")
echo "ARTIFACTS=$out"
# Isolate the experimental example executable and compiler clock from normal builds.
export CARGO_TARGET_DIR="$(realpath -m target/a5-sprint-$name)"
{
    git rev-parse HEAD
    git status --short
    rustc -V
    cargo -V
    uname -a
    env | LC_ALL=C sort | grep '^ARANHAPET_'
} > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates tools)
run() {
    local step=$1; shift
    echo "running $step"
    if [[ "$step" == dynamic ]]; then
        if "$@" 2>&1 | tee "$out/$step.log"; then
            echo "$step=PASS" | tee -a "$out/status.txt"
            return 0
        fi
        echo "$step=FAIL" | tee -a "$out/status.txt"
        return 1
    fi
    if "$@" > "$out/$step.log" 2>&1; then
        echo "$step=PASS" | tee -a "$out/status.txt"
    else
        echo "$step=FAIL" | tee -a "$out/status.txt"
        tail -30 "$out/$step.log"
        return 1
    fi
}
failed=0
if run fmt cargo fmt --all -- --check && \
   run tests cargo test --locked -p spider-bridge --example research_motion_probe a5_sprint_ && \
   run release cargo build --release --locked -p spider-bridge --example research_motion_probe; then
    run dynamic "$CARGO_TARGET_DIR/release/examples/research_motion_probe" "$out" --h4-audit || failed=1
    run report python3 tools/h4_a5_sprint_report.py "$out" "$name" || failed=1
else
    failed=1
fi
archive="$out.tar.gz"
tar -czf "$archive" -C "$(dirname "$out")" "$(basename "$out")"
echo "ARCHIVE=$archive"
exit "$failed"
