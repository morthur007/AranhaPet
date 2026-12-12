#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
out=$(mktemp -d artifacts/stage24-h4-a2b-XXXXXX)
echo "ARTIFACTS=$(realpath "$out")"
{ git rev-parse HEAD; git status --short; rustc -V; cargo -V; uname -a; } > "$out/metadata.txt"
git diff HEAD --binary > "$out/local-changes.patch"
while IFS= read -r -d '' file; do
    rc=0
    git diff --no-index --binary -- /dev/null "$file" >> "$out/local-changes.patch" || rc=$?
    if ((rc > 1)); then exit "$rc"; fi
done < <(git ls-files -z --others --exclude-standard \
    crates/spider-core/src/brake_reach.rs \
    crates/spider-bridge/examples/ground_envelope/a02_metrics.rs \
    tools/run_stage24_h4_a2b_checks.sh docs/h4-a2b-a02-baseline.tsv \
    crates/spider-bridge/examples/ground_envelope/a2b_stop.rs docs/ESTAGIO_H4_A2B.md \
    docs/ESTAGIO_H4_A2B_R2.md)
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
# Do not spend time on dynamic screening if the code does not compile.
if ((failed)); then
    echo 'status=H4_A2B_CODE_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
run benchmark cargo test --release --locked -p spider-core benchmark_body_reach -- --ignored --nocapture
cp docs/h4-a2b-a02-baseline.tsv "$out/baseline.tsv"
# All former Stop and swing forecasts remain intact. The twelve original
# cases are held fixed even if wide-recovery or pull-paced starts passing.
run dynamic env ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 cargo run --release --locked -p spider-bridge \
    --example research_motion_probe -- "$out" --h4-audit
# Compare identical cases and parameters rather than adaptive selection.
# No claim of closure if a case is missing or a previously passing case regresses.
{
    printf 'species\tcase\told_status\tnew_status\told_speed_bl_s\tnew_speed_bl_s\told_stroke_u\tnew_stroke_u\tparameter_match\n'
    while IFS=$'\t' read -r species case_name old_status old_speed old_stroke _; do
        [[ "$species" == species ]] && continue
        summary="$out/$species/stride-calibration/summary.tsv"
        result=""
        if [[ -f "$summary" ]]; then
            result=$(awk -F '\t' -v name="$case_name" '$1==name {print $2 "\t" $3 "\t" $4; exit}' "$summary")
        fi
        if [[ -n "$result" ]]; then
            IFS=$'\t' read -r new_status new_speed new_stroke <<< "$result"
            match=$(awk -v a="$old_speed" -v b="$new_speed" -v c="$old_stroke" -v d="$new_stroke" \
                'BEGIN {if (b=="-" || d=="-") print "NO"; else print ((a-b)^2<=1e-12 && (c-d)^2<=1e-12 ? "YES" : "NO")}')
        else
            new_status=NOT_RUN; new_speed=-; new_stroke=-; match=NO
        fi
        printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$species" "$case_name" \
            "$old_status" "$new_status" "$old_speed" "$new_speed" "$old_stroke" "$new_stroke" "$match"
    done < "$out/baseline.tsv"
} > "$out/regressions.tsv"
# All twelve points are mandatory; the two labels are diagnostics only.
if awk -F '\t' 'NR>1 && !($1=="phidippus_regius" && $2=="run-target") {n++; if ($9!="YES" || $4!="PASS") bad=1} END{exit (n!=11 || bad)}' "$out/regressions.tsv"; then
    echo 'stop_regressions=PASS' | tee -a "$out/status.txt"
else
    echo 'stop_regressions=FAIL' | tee -a "$out/status.txt"
    failed=1
fi
if awk -F '\t' 'NR>1 && $1=="phidippus_regius" && $2=="run-target" {n++; if ($4!="PASS" || $9!="YES") bad=1} END{exit (n!=1 || bad)}' "$out/regressions.tsv"; then
    echo 'run_boundary=PASS' | tee -a "$out/status.txt"
else
    echo 'run_boundary=FAIL' | tee -a "$out/status.txt"
    failed=1
fi
if awk -F '\t' 'NR>1 {n++; key=$1 SUBSEP $2; if (seen[key]++ || $4!="PASS" || $9!="YES") bad=1} END{exit (n!=12 || bad)}' "$out/regressions.tsv"; then
    echo 'regressions=PASS' | tee -a "$out/status.txt"
else
    echo 'regressions=FAIL' | tee -a "$out/status.txt"
    failed=1
fi
grep -E 'A2B_(REPAIR|UNRESOLVED)' "$out/dynamic.log" > "$out/spatial-search.log" || true
run workspace python3 tools/h32b_workspace.py "$out"
run visual python3 tools/h24_replay.py "$out"
run tests env PROPTEST_CASES=10000 cargo test --workspace --locked
if ((failed)); then
    echo 'status=H4_A2B_REVIEW_REQUIRED' | tee -a "$out/status.txt"
    exit 1
fi
echo 'status=H4_A2B_12_CASES_PASSED_PENDING_VISUAL_REVIEW' | tee -a "$out/status.txt"
