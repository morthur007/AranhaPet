#!/usr/bin/env bash
# Validação reproduzível do Estágio 3 em Fedora/Linux com Rust 1.100.1.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

STAMP="$(date +%Y%m%d-%H%M%S)"
RUN_DIR="$ROOT/artifacts/stage3-run-$STAMP"
LOG_DIR="$RUN_DIR/logs"
RENDER_DIR="$RUN_DIR/render"
mkdir -p "$LOG_DIR" "$RENDER_DIR/world-maps" "$RENDER_DIR/scenarios"

STATUS=0
run_step() {
  local name="$1"
  shift
  local log="$LOG_DIR/${name}.log"
  printf '\n===== %s =====\n' "$name" | tee "$log"
  printf 'COMMAND:' | tee -a "$log"
  printf ' %q' "$@" | tee -a "$log"
  printf '\n' | tee -a "$log"
  "$@" 2>&1 | tee -a "$log"
  local code=${PIPESTATUS[0]}
  printf '\nEXIT_CODE=%s\n' "$code" | tee -a "$log"
  if [[ $code -ne 0 ]]; then STATUS=1; fi
  return 0
}

{
  echo "stage=3"
  echo "timestamp=$STAMP"
  echo "rustc=$(rustc --version 2>&1 || true)"
  echo "cargo=$(cargo --version 2>&1 || true)"
  echo "active_toolchain=$(rustup show active-toolchain 2>&1 || true)"
  echo "proptest_cases=10000"
  echo "proptest_command=PROPTEST_CASES=10000 cargo test --workspace --locked"
  echo "fuzz_ticks_per_seed=10000"
  echo "fuzz_seeds=1,1592598566,464367618"
  echo "git_head=$(git rev-parse HEAD 2>/dev/null || echo NO_GIT_METADATA)"
  echo "git_status=$(git status --short 2>/dev/null | tr '\n' ';' || echo NO_GIT_METADATA)"
} > "$RUN_DIR/metadata.txt"

run_step 00_fmt_check cargo fmt --all -- --check
run_step 01_clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run_step 02_tests_proptest_10000 env PROPTEST_CASES=10000 cargo test --workspace --locked
run_step 03_world_maps cargo run --locked -p spider-runtime -- maps layouts/world --species species/generic.ron --out "$RENDER_DIR/world-maps"
run_step 04_stage3_scenarios cargo run --locked -p spider-runtime -- suite scenarios/world --species species/generic.ron --out "$RENDER_DIR/scenarios" --fuzz-ticks 10000 --seeds 1,1592598566,464367618

# Também renderiza os cenários oficiais do Estágio 2 para facilitar a comparação
# visual; a regressão dos hashes Stage 2 já é executada em `cargo test`.
for scenario in scenarios/walk/*.ron; do
  name="$(basename "$scenario" .ron)"
  run_step "stage2_render_${name}" cargo run --locked -p spider-render -- walk "$scenario" --out "$RENDER_DIR/stage2/$name"
done

if command -v sha256sum >/dev/null 2>&1; then
  find "$RENDER_DIR" -type f \( -name '*.svg' -o -name '*.png' -o -name '*.txt' -o -name '*.csv' \) -print0 \
    | sort -z | xargs -0 -r sha256sum > "$RUN_DIR/render-sha256.txt"
fi

cat > "$RUN_DIR/summary.txt" <<SUMMARY
ESTÁGIO 3 — VALIDAÇÃO
run_dir=$RUN_DIR
rustc=$(rustc --version 2>&1 || true)
cargo=$(cargo --version 2>&1 || true)
proptest_cases=10000
proptest_command=PROPTEST_CASES=10000 cargo test --workspace --locked
stage3_fuzz=10000 ticks/seed; each seed is run twice and hashes are compared
fuzz_seeds=1,1592598566,464367618
status=$([[ $STATUS -eq 0 ]] && echo PASS || echo FAIL)
Veja logs/*.log e render/scenarios/suite-summary.txt.
SUMMARY

printf '\nRESULTADO: %s\nARTEFATOS: %s\n' "$([[ $STATUS -eq 0 ]] && echo PASS || echo FAIL)" "$RUN_DIR"
exit "$STATUS"
