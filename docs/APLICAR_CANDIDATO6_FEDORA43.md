# Aplicar e validar o candidato corrigido6 no Fedora 43

Use uma cópia limpa da pasta `projeto-estagio3` extraída deste pacote. Entre na raiz do projeto e execute:

```bash
source "$HOME/.cargo/env"
rustup show active-toolchain
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
env PROPTEST_CASES=10000 cargo test --workspace --locked
./tools/run_stage3_checks.sh
```

A execução deve terminar com código zero em todos os comandos. Confira especialmente o relatório `artifacts/stage3-run-*/render/scenarios/suite-summary.txt` e a saída do fuzz de 10.000 ticks por seed.

Não edite `golden/stage2_hashes.txt`, não altere `crates/spider-core` e não reduza a folga mínima de 6 px. Se algum teste falhar, compacte a pasta `artifacts/stage3-run-*` mais recente junto do log integral do terminal.
