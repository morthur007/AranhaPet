#!/usr/bin/env bash
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
[[ ! -f "$HOME/.cargo/env" ]] || source "$HOME/.cargo/env"
mkdir -p artifacts
OUT="$(mktemp -d "$ROOT/artifacts/stage31-$(date +%Y%m%d-%H%M%S)-XXXXXX")"
STATUS=0
run_step() {
    local name="$1"; shift
    "$@" 2>&1 | tee "$OUT/$name.log"
    local code=${PIPESTATUS[0]}
    echo "$name=$code" >> "$OUT/status.txt"
    if ((code != 0)); then STATUS=1; fi
    return "$code"
}
{ git rev-parse HEAD; git status --short; rustc --version; cargo --version; } > "$OUT/metadata.txt" 2>&1
run_step checksums python3 tools/check_stage31_baseline.py || true
run_step registry python3 tools/spider-species selftest || true
run_step core_tree cargo tree --locked -p spider-core || true
run_step world_tree cargo tree --locked -p spider-world || true
if grep -Fq spider-bridge "$OUT/core_tree.log" "$OUT/world_tree.log" || grep -Rnw --include='*.rs' crates/spider-core/src crates/spider-world/src crates/spider-render/src -e px_per_u; then
    echo 'isolation=FAIL' >> "$OUT/status.txt"; STATUS=1
else
    echo 'isolation=PASS' >> "$OUT/status.txt"
fi
run_step fmt cargo fmt --all -- --check || true
run_step clippy cargo clippy --workspace --all-targets --locked -- -D warnings || true
run_step tests env PROPTEST_CASES=10000 cargo test --workspace --locked || true
run_step bridge cargo run --release --locked -p spider-bridge --example scale_probe -- "$OUT/bridge" || true
run_step integrated bash tools/run_stage3_checks.sh || true
RUN_DIR="$(sed -n 's/^ARTEFATOS: //p' "$OUT/integrated.log" | tail -n 1)"
if [[ "$RUN_DIR" == "$ROOT"/artifacts/stage3-run-* && -d "$RUN_DIR" ]]; then
    cp -a "$RUN_DIR" "$OUT/integrated"
    run_step hashes python3 tools/check_stage31_baseline.py --world "$OUT/integrated/render/scenarios/scenario-summary.csv" || true
else
    echo 'integrated_artifacts_missing=1' >> "$OUT/status.txt"; STATUS=1
fi
# Visual changes are review artifacts only; no frozen snapshot is replaced.
if ((STATUS != 0)); then echo 'status=FAIL' >> "$OUT/status.txt"
else echo 'status=PASS_SAMPLED_PENDING_VISUAL_REVIEW' >> "$OUT/status.txt"; fi
printf 'ARTIFACTS=%s\n' "$OUT"
exit "$STATUS"
