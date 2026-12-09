#!/usr/bin/env bash
# Executa as verificações Rust e gera os relatórios visuais do Estágio 2.
# Deve ser executado a partir de qualquer diretório; o root é inferido pelo local do script.
set -u

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT" || exit 2

# Carrega rustup na sessão atual quando o script é chamado em shell sem login.
if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
fi

STAMP="$(date +%Y%m%d-%H%M%S)"
ARTIFACTS_BASE="${STAGE2_OUTPUT_DIR:-$ROOT/artifacts}"
RUN_DIR="$ARTIFACTS_BASE/stage2-run-$STAMP"
LOG_DIR="$RUN_DIR/logs"
RUST_RENDER_DIR="$RUN_DIR/rust-render"
REPORT_DIR="$RUN_DIR/reports"
META_DIR="$RUN_DIR/metadata"

mkdir -p "$LOG_DIR" "$RUST_RENDER_DIR" "$REPORT_DIR" "$META_DIR"

OVERALL_FAIL=0
SUMMARY="$RUN_DIR/summary.txt"
: > "$SUMMARY"

run_step() {
    local name="$1"
    shift
    local logfile="$LOG_DIR/$name.log"
    local status
    local rc=0

    printf 'Executando: %s\n' "$name"
    {
        printf '$'
        printf ' %q' "$@"
        printf '\n\n'
    } > "$logfile"
    if "$@" >>"$logfile" 2>&1; then
        status="PASS"
    else
        rc=$?
        status="FAIL (exit $rc)"
        OVERALL_FAIL=1
    fi
    printf '%-28s %s\n' "$name" "$status" | tee -a "$SUMMARY"
    return 0
}

run_proptest_step() {
    local name="03_tests_proptest_10000"
    local logfile="$LOG_DIR/$name.log"
    local status
    local rc=0
    printf 'Executando: %s\n' "$name"
    {
        echo '$ PROPTEST_CASES=10000 cargo test --workspace --locked'
        echo 'PROPTEST_CASES=10000'
        echo 'Os testes property-based também fixam ProptestConfig::with_cases(10_000) no código.'
        echo
    } > "$logfile"
    if PROPTEST_CASES=10000 cargo test --workspace --locked >> "$logfile" 2>&1; then
        status="PASS"
    else
        rc=$?
        status="FAIL (exit $rc)"
        OVERALL_FAIL=1
    fi
    printf '%-28s %s\n' "$name" "$status" | tee -a "$SUMMARY"
}

cat > "$RUN_DIR/README.txt" <<'README'
ARTEFATOS DO ESTÁGIO 2

logs/
  Saída bruta e separada de fmt, clippy, testes e cada renderização.

rust-render/
  Saídas produzidas pelo binário Rust spider-render: SVG, PNG e relatórios TXT.
  Cada cenário tem sua própria pasta; contact-sheet fica na raiz desta pasta.

reports/python-reference/
  Cópia dos artefatos pré-existentes do harness Python independente.
  Eles são referências/diagnósticos e NÃO contam como execução Rust.

metadata/
  Versões da toolchain, informações da máquina e checksums dos fontes.

summary.txt
  PASS/FAIL resumido por etapa. A saída detalhada está em logs/.

Este script não atualiza snapshots, não cria golden hashes e não cria tag Git.
Essas ações dependem da validação técnica e da aprovação do usuário.
README

{
    echo "Data: $(date --iso-8601=seconds 2>/dev/null || date)"
    echo "Diretório: $ROOT"
    echo "Sistema: $(uname -a 2>/dev/null || echo desconhecido)"
    echo
    echo "--- rustc ---"
    rustc --version 2>&1 || true
    echo "--- cargo ---"
    cargo --version 2>&1 || true
    echo "--- rustup active toolchain ---"
    rustup show active-toolchain 2>&1 || true
    echo "--- proptest cases ---"
    echo "PROPTEST_CASES=10000"
    echo "--- git ---"
    if git rev-parse --show-toplevel >/dev/null 2>&1; then
        git rev-parse HEAD 2>&1 || true
        git status --short 2>&1 || true
    else
        echo "Sem metadados Git neste pacote (diretório .git ausente)."
    fi
} > "$META_DIR/environment.txt"

if ! command -v cargo >/dev/null 2>&1; then
    echo "ERRO: cargo não encontrado. Instale Rust via rustup e a toolchain 1.100.1." | tee -a "$SUMMARY"
    echo "$RUN_DIR"
    exit 127
fi

# Não atualizar snapshots automaticamente durante esta execução.
export INSTA_UPDATE=no

run_step "01_fmt" cargo fmt --all -- --check
run_step "02_clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
run_proptest_step

# Renderiza cada cenário separadamente. O comando também grava um relatório TXT.
for scenario in straight accelerate_stop circle spin zigzag; do
    run_step "render_$scenario" cargo run --locked -p spider-render -- \
        walk "scenarios/walk/$scenario.ron" --out "$RUST_RENDER_DIR/$scenario"
done

# Contact sheet consolidada (e SVG equivalente).
run_step "render_contact_sheet" cargo run --locked -p spider-render -- walk-sheet \
    scenarios/walk/straight.ron \
    scenarios/walk/accelerate_stop.ron \
    scenarios/walk/circle.ron \
    scenarios/walk/spin.ron \
    scenarios/walk/zigzag.ron \
    --out "$RUST_RENDER_DIR/contact-sheet.png"

# Agrega métricas calculadas pelo próprio binário Rust nos relatórios de cada cenário.
run_step "collect_rust_metrics" python3 "$SCRIPT_DIR/collect_stage2_reports.py" "$RUST_RENDER_DIR"

# Preserva os relatórios de referência em uma pasta explicitamente separada.
if [ -d "$ROOT/out/reference" ]; then
    mkdir -p "$REPORT_DIR/python-reference"
    cp -a "$ROOT/out/reference/." "$REPORT_DIR/python-reference/"
fi
cp -f "$ROOT/docs/ESTAGIO2_V2_STATUS.md" "$REPORT_DIR/ESTAGIO2_V2_STATUS.md" 2>/dev/null || true

# Checksums de código/configuração para identificar exatamente o que foi executado.
if command -v sha256sum >/dev/null 2>&1; then
    find crates species scenarios -type f -print0 \
        | sort -z \
        | xargs -0 -r sha256sum > "$META_DIR/source-sha256.txt"
elif command -v shasum >/dev/null 2>&1; then
    find crates species scenarios -type f -print0 \
        | sort -z \
        | xargs -0 -r shasum -a 256 > "$META_DIR/source-sha256.txt"
fi

{
    echo
    if [ "$OVERALL_FAIL" -eq 0 ]; then
        echo "RESULTADO GLOBAL: todas as etapas terminaram com exit code 0."
    else
        echo "RESULTADO GLOBAL: houve uma ou mais falhas. Consulte logs/ e summary.txt."
    fi
    echo "Artefatos: $RUN_DIR"
} | tee -a "$SUMMARY"

printf '\nPasta de resultados: %s\n' "$RUN_DIR"
if [ "$OVERALL_FAIL" -eq 0 ]; then
    exit 0
else
    exit 1
fi
