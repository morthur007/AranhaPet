#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h4-a3a-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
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
    echo 'status=H4_A3A_CODE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
# Do not re-run the frozen A2b matrix in this new experiment. It is still
# available through run_stage24_h4_a2b_checks.sh, with the same exact gates.
run dynamic env ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A3=1 cargo run --release --locked -p spider-bridge --example research_motion_probe -- "$out" --h4-audit
{
    printf 'species\trequested_run_bl_s\tadmitted_bl_s\trun_status\twalk_status\n'
    for species in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do
        file="$out/$species/a3-envelope.txt"
        if [[ -f "$file" ]]; then
            awk -F= -v species="$species" '$1=="requested_run_bl_s" {r=$2} $1=="admitted_bl_s" {a=$2} $1=="run_status" {s=$2} $1=="walk_status" {w=$2} END {printf "%s\t%s\t%s\t%s\t%s\n",species,r,a,s,w}' "$file"
        else
            printf '%s\t-\t-\tNOT_RUN\tFAIL\n' "$species"
        fi
    done
} > "$out/a3-envelope.tsv"
if awk -F '\t' 'NR>1 {n++; if ($5!="PASS" || ($4!="TARGET_PASS" && $4!="DERATED") || $3=="-" || $3+0<=0 || $3+0>$2+0+1e-9) bad=1} END {exit(n!=3 || bad)}' "$out/a3-envelope.tsv"; then
    echo 'sampled_admission=PASS' | tee -a "$out/status.txt"
else
    echo 'sampled_admission=FAIL' | tee -a "$out/status.txt"
    failed=1
fi
if awk -F '\t' 'NR>1 {n++; if ($4!="TARGET_PASS") bad=1} END {exit(n!=3 || bad)}' "$out/a3-envelope.tsv"; then
    echo 'run_targets=PASS' | tee -a "$out/status.txt"
else
    echo 'run_targets=REVIEW_REQUIRED' | tee -a "$out/status.txt"
fi
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A3A_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_A3A_SAMPLED_POINTS_PENDING_STATE_GOVERNOR' | tee -a "$out/status.txt"
