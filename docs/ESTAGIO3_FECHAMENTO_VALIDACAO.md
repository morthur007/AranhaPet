# Fechamento do Estágio 3 — revisão experimental

Base revisada: `3734efd7bb3957f4d20499c03ce5901ce87c7bf4`.

- A troca de suporte planejada e a contagem de releases já existem; não se reimplementam nesta revisão.
- Snapshot novo apenas da legenda SVG; não se atualizam golden do Estágio 2.
- Os espelhos `same_group` e `reflected_group` são relatados separadamente. Ambos devem passar o piso de 6 px para considerar o experimento completo; uma falha mantém os resultados já obtidos.
- A grade tem 4 espécies × 3 protocolos × 5 velocidades (inclui 45 px/s, o cruzeiro) × 9 taxas × 2 sentidos = 1080 células. Todas as taxas baixas são medidas em todas as condições. A cobertura incompleta e as duplicatas são erros; não se extrapola segurança. O prefixo exige zero violações e folga >= 8 px em todas as condições selecionadas.
- O teto móvel global é o maior limite de célula, não o menor: a seleção local continua no `YawTable`. Células com limite zero permanecem no CSV, mas impedem a emissão de uma configuração RON adotável para a espécie. Nenhuma tabela em `species/yaw` é sobrescrita.
- Os limites são candidatos discretos, não prova de segurança para todas as poses intermediárias. Validar navegação integrada após qualquer adoção explícita.
- A causa da assimetria e a decisão de reabrir o Estágio 2 permanecem pendentes dos dados. Não se escolhe outra geometria nem se altera o scheduler.

## Execução

Na raiz, com Rust fixado pelo projeto e Python com matplotlib:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
env PROPTEST_CASES=10000 cargo test --workspace --locked
./tools/run_stage3_checks.sh
bash tools/run_stage3_experiments.sh
```

Se o fmt apontar mudanças, revisar `cargo fmt --all` e o diff, sem alterar o core congelado. Não copiar tabelas automaticamente. O diretório experimental contém os CSVs, os três heatmaps, os relatórios dos espelhos, `yaw-asymmetry.md`, logs e tabelas candidatas (quando publicáveis). O status do script indica que os comandos finalizaram, não certifica uma espécie com células de limite zero.

Antes de encerrar: revisar os CSVs e folgas, registrar a conclusão em `docs/DECISIONS.md` e validar novamente a suíte de mundo com a tabela candidata escolhida. Se nenhum limite estacionário prático tiver a margem pedida, decidir explicitamente se o modo de pivô por passos justifica reabrir o Estágio 2.
