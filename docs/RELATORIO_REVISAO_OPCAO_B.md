# Relatório da revisão — Estágio 2 v2 / geometria B

## Decisões aplicadas

- `foot_lookahead` permanece em **0,18 s** em `species/generic.ron`.
- Fórmula e escalonador não foram alterados.
- A fase medida do grupo B em relação a A permanece dentro de `[0,35; 0,65]` nos cinco cenários de referência.
- Atraso médio de referência a 45 px/s: aproximadamente **+9,89 px**. Isso fica abaixo de `step_threshold=18 px`, mas acima da meta de calibração proposta de ±4,5 px. A meta de ±4,5 px não é tratada como invariante obrigatória.
- Geometria B aplicada: `l1=90 px`, `l2=80 px` em todas as patas da espécie `generic` e na espécie auxiliar dos testes.
- Alcance máximo preservado: **170 px**. Alcance mínimo geométrico: **10 px** (+ `EPS` do IK).
- Limite de folga obrigatório continua em **6 px**; não foi afrouxado.

## Medidas de referência após a geometria B

| Cenário | Folga mínima | Tick | Par | Segmentos | Violações | Hash |
|---|---:|---:|---|---|---:|---|
| Reta | 11,035961 px | 47 | L3/L4 | hip-knee / hip-knee | 0 | `09aa1a7ad9377fe5` |
| Aceleração/parada | 10,927259 px | 40 | R1/R2 | hip-knee / knee-foot | 0 | `88147d0ba9779b53` |
| Círculo | 10,808526 px | 46 | R1/R2 | hip-knee / knee-foot | 0 | `fc5f7ba85e67fbf8` |
| Giro | 9,701242 px | 165 | L3/L4 | hip-knee / hip-knee | 0 | `1775f6e2e2feed74` |
| Zigue-zague | 10,417165 px | 550 | L3/L4 | hip-knee / hip-knee | 0 | `b6fb9e641774913f` |

Essas medidas vêm do harness Python independente. São evidência de referência e não substituem a nova execução Rust após a mudança.

Fuzz Python de referência: seed `0x5eed2026`, duas execuções de 10.000 ticks, hashes `ce5392224ae58b69` iguais e zero violações.

## Alterações na validação Rust

- Teste unitário da IK 90/80: alvo na raiz, alvo abaixo do alcance mínimo e alvo dentro do intervalo alcançável.
- Teste da espécie RON para verificar as oito patas em 90/80, alcance máximo 170 e diferença 10.
- Teste dos quadros de todos os cenários para verificar alcance mínimo/máximo do pé IK e da âncora.
- Relatório individual Rust inclui fase medida A/B e menor folga entre segmentos das patas vizinhas, com tick, par e segmentos.
- `tools/collect_stage2_reports.py` agrega os relatórios Rust em `scenario-summary.csv`.
- `tools/run_stage2_checks.sh` registra e executa explicitamente `PROPTEST_CASES=10000 cargo test --workspace --locked`.

## Estado de execução e aprovação

O ambiente de preparação deste pacote não possui `rustc`, `cargo` ou `rustfmt`. Portanto, os novos testes e relatórios Rust foram escritos, mas **não executados aqui**. A execução Rust anterior informada pelo usuário no Fedora antecede a geometria B e não valida esta revisão.

O harness Python foi reexecutado e passou nos cinco cenários e no fuzz de 10.000 ticks. A contact sheet e as imagens individuais em `out/reference/` são explicitamente imagens de referência Python.

Ainda faltam:

1. Aplicar os arquivos no clone Git do Fedora.
2. Executar fmt, clippy e testes Rust usando o script.
3. Conferir os relatórios e imagens gerados pelo binário Rust.
4. Aprovar os novos snapshots e imagens.
5. Só então gerar `golden/stage2_hashes.txt` e a tag Git `estagio2-v2`.

Nenhum golden foi escrito e nenhuma tag foi criada. O Estágio 3 continua bloqueado.
