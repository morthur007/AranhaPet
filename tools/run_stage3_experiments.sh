#!/usr/bin/env bash
# Experimentos Stage 3: não adota automaticamente nenhuma tabela gerada.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1
if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi
OUT="${1:-artifacts/stage3-experiments-$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$OUT" || exit 1
# A saída é um conjunto imutável por execução. Evita combinar CSVs antigos e novos.
if [[ -e "$OUT/metadata.txt" ]]; then
  echo "Diretório já utilizado: $OUT" >&2
  exit 1
fi
{
  echo "git_head=$(git rev-parse HEAD)"
  echo "rustc=$(rustc --version 2>&1)"
  echo "cargo=$(cargo --version 2>&1)"
  git status --short
} > "$OUT/metadata.txt"
status=0
python3 -m unittest discover -s tools -p test_yaw_certification.py > "$OUT/certification-tests.log" 2>&1 || status=1
cargo run --release --locked -p spider-world --example mirror_walk -- "$OUT/mirrors" > "$OUT/mirrors.log" 2>&1 || status=1
# O stdout do exemplo é CSV; stderr é preservado em um log separado.
if cargo run --release --locked -p spider-world --example yaw_sweep > "$OUT/yaw_sweep.csv" 2> "$OUT/yaw_sweep.log"; then
  python3 tools/yaw_tables.py "$OUT" > "$OUT/yaw_tables.log" 2>&1 || status=1
  python3 tools/yaw_asymmetry.py "$OUT" > "$OUT/yaw_asymmetry.log" 2>&1 || status=1
else
  status=1
fi
printf 'status=%s\n' "$([[ $status -eq 0 ]] && echo PASS || echo FAIL)" > "$OUT/summary.txt"
printf 'Artefatos: %s\n' "$OUT"
exit "$status"
