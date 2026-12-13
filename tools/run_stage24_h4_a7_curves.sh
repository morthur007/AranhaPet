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
export ARANHAPET_H4_A6_R3="$name" ARANHAPET_H4_A7_CURVES=1
export ARANHAPET_H4_A7_CURVE_LEAD="${ARANHAPET_H4_A7_CURVE_LEAD:-1.0}"
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 ARANHAPET_H4_A6=1
unset ARANHAPET_H4_A5 ARANHAPET_H4_A5_SPRINT ARANHAPET_H4_A5_ASCENDING ARANHAPET_H4_A5_ASCENDING_BRAKE
unset ARANHAPET_H4_A5_WOLF_ONLY ARANHAPET_H4_A5_REUSE_APPROVED ARANHAPET_H4_A5_SPEED_PROFILE
unset ARANHAPET_H4_A3 ARANHAPET_H4_A3B ARANHAPET_H4_BRAKE_BOUNDARY ARANHAPET_H4_BRAKE_TICKS
export ARANHAPET_H4_A5_POPULATION="${ARANHAPET_H4_A5_POPULATION:-48}"
export ARANHAPET_H4_A5_GENERATIONS="${ARANHAPET_H4_A5_GENERATIONS:-32}"
export ARANHAPET_H4_A5_AUDIT="${ARANHAPET_H4_A5_AUDIT:-12}"
export ARANHAPET_H4_A5_REVISION=$(git rev-parse HEAD)
# Same per-species target directory as the successful R3 runs; Cargo rebuilds changed sources.
export CARGO_TARGET_DIR="$(realpath -m target/a5-sprint-$name)"
mkdir -p artifacts
out=$(realpath "$(mktemp -d "artifacts/stage24-h4-a7-curves-r2-$name-XXXXXX")")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; env | LC_ALL=C sort | grep '^ARANHAPET_'; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates tools docs species)
run() {
    local step=$1; shift
    echo "running $step"
    if [[ "$step" == dynamic ]]; then
        if "$@" 2>&1 | tee "$out/$step.log"; then
            echo "$step=PASS" | tee -a "$out/status.txt"; return 0
        fi
    elif "$@" > "$out/$step.log" 2>&1; then
        echo "$step=PASS" | tee -a "$out/status.txt"; return 0
    fi
    echo "$step=FAIL" | tee -a "$out/status.txt"
    tail -30 "$out/$step.log"
    return 1
}
failed=0
if run library_hashes bash -c 'cd species/gaits/a6 && sha256sum -c SHA256SUMS && cd ../a6-r3 && sha256sum -c SHA256SUMS && cd ../a7 && sha256sum -c SHA256SUMS' && \
   run fmt cargo fmt --all -- --check && \
   run core cargo test --locked -p spider-core && \
   run library_tests cargo test --locked -p spider-bridge --example research_motion_probe a7_ && \
   run clippy cargo clippy --locked -p spider-bridge --example research_motion_probe -- -D warnings && \
   run release cargo build --release --locked -p spider-bridge --example research_motion_probe; then
    run dynamic "$CARGO_TARGET_DIR/release/examples/research_motion_probe" "$out" --h4-audit || failed=1
    run report python3 tools/h4_a7_curves_report.py "$out" "$name" || failed=1
else
    failed=1
fi
if ((failed)); then
    echo 'status=H4_A7_CURVES_REVIEW_REQUIRED' | tee -a "$out/status.txt"
else
    echo 'status=H4_A7_CURVES_SAMPLED_PASS' | tee -a "$out/status.txt"
fi
archive="$out.tar.gz"
tar -czf "$archive" -C "$(dirname "$out")" "$(basename "$out")"
echo "ARCHIVE=$archive"
exit "$failed"
