#!/usr/bin/env bash
# Experimental runner; leaves the A6 library and normal A5 runner untouched.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
export ARANHAPET_H4_A5_ASCENDING_BRAKE="${ARANHAPET_H4_A5_ASCENDING_BRAKE:-fixed}"
case "$ARANHAPET_H4_A5_ASCENDING_BRAKE" in
    fixed) prefix=stage24-h4-a5-ascending ;;
    scaled) prefix=stage24-h4-a5-ascending-scaled ;;
    *) echo "ascending brake mode must be fixed or scaled" >&2; exit 2 ;;
esac
out=$(realpath "$(mktemp -d "artifacts/$prefix-XXXXXX")")
echo "ARTIFACTS=$out"
export ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 ARANHAPET_H4_A5=1
export ARANHAPET_H4_A5_ASCENDING=1 ARANHAPET_H4_A5_SPEED_PROFILE=expanded
export ARANHAPET_H4_BRAKE_TICKS=5
export ARANHAPET_H4_A5_POPULATION="${ARANHAPET_H4_A5_POPULATION:-24}"
export ARANHAPET_H4_A5_GENERATIONS="${ARANHAPET_H4_A5_GENERATIONS:-16}"
export ARANHAPET_H4_A5_AUDIT="${ARANHAPET_H4_A5_AUDIT:-4}"
export ARANHAPET_H4_A5_REVISION=$(git rev-parse HEAD)
unset ARANHAPET_H4_A6 ARANHAPET_H4_A3 ARANHAPET_H4_A3B ARANHAPET_H4_BRAKE_BOUNDARY
unset ARANHAPET_H4_A5_WOLF_ONLY ARANHAPET_H4_A5_REUSE_APPROVED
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
done < <(git ls-files -z --others --exclude-standard crates tools)
run() {
    local name=$1; shift
    echo "running $name"
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -30 "$out/$name.log"
        return 1
    fi
}
failed=0
if run fmt cargo fmt --all -- --check && \
   run tests cargo test --locked -p spider-bridge --example research_motion_probe a5_ && \
   run release cargo build --release --locked -p spider-bridge --example research_motion_probe; then
    run dynamic target/release/examples/research_motion_probe "$out" --h4-audit || failed=1
    # Always report incomplete/failed trajectories too.
    run report python3 tools/h4_a5_ascending_report.py "$out" || failed=1
else
    failed=1
fi
archive="$out.tar.gz"
tar -czf "$archive" -C "$(dirname "$out")" "$(basename "$out")"
echo "ARCHIVE=$archive"
exit "$failed"
