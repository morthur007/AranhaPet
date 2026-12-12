#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h4-a3b-XXXXXX)
# Use an absolute path for the Rust example and all evidence.
out=$(realpath "$out")
echo "ARTIFACTS=$out"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard crates/spider-core/src crates/spider-bridge/examples tools docs)
failed=0
run() {
    local name=$1; shift
    echo "running $name"
    if "$@" > "$out/$name.log" 2>&1; then
        echo "$name=PASS" | tee -a "$out/status.txt"
    else
        echo "$name=FAIL" | tee -a "$out/status.txt"
        tail -40 "$out/$name.log"
        failed=1
    fi
}
run fmt cargo fmt --all -- --check
run core cargo test --locked -p spider-core
run trace_test cargo test --locked -p spider-bridge --example research_motion_probe
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
if ((failed)); then
    echo 'status=H4_A3B_CODE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
run dynamic env ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A3B=1 cargo run --release --locked -p spider-bridge --example research_motion_probe -- "$out" --h4-audit
{
    printf 'species\tstatus\trequested_bl_s\tcap_bl_s\tpeak_bl_s\ttracking_distance_ratio\tlongest_zero_gap_ticks\tmin_reach_u\tstate_limits\treserve_stops\n'
    for species in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do
        file="$out/$species/a3b-governor.txt"
        if [[ -f "$file" ]]; then
            awk -F= -v species="$species" '{a[$1]=$2} END {printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n",species,a["status"],a["requested_run_bl_s"],a["cap_bl_s"],a["peak_bl_s"],a["tracking_distance_ratio"],a["longest_zero_gap_ticks"],a["min_reach_u"],a["state_limits"],a["reserve_stops"]}' "$file"
        else
            printf '%s\tNOT_RUN\t-\t-\t-\t-\t-\t-\t-\t-\n' "$species"
        fi
    done
} > "$out/a3b-summary.tsv"
if awk -F '\t' 'NR>1 {n++; if ($2!="PASS" || $4+0<=0 || $4+0>$3+0+1e-9 || $5+0>$4+0+1e-9 || $6+0<0.85 || $7+0>3 || $8+0<8) bad=1} END {exit(n!=3 || bad)}' "$out/a3b-summary.tsv"; then
    echo 'governor_transitions=PASS' | tee -a "$out/status.txt"
else
    echo 'governor_transitions=FAIL' | tee -a "$out/status.txt"
    failed=1
fi
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A3B_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_A3B_REFERENCE_GOVERNOR_SAMPLED_PASS' | tee -a "$out/status.txt"
