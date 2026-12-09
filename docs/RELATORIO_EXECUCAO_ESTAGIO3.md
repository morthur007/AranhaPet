# Relatório de execução — Estágio 3

**Data da auditoria:** 2026-12-08  
**Pacote:** `spider-estagio3-exportacao-completa.zip`  
**Resultado:** implementação candidata revisada; **fechamento formal não certificado**.

## 1. Conclusão executiva

A exportação contém uma implementação integrada de mundo, trilhos, oclusão, grafo, A*, Dijkstra-oráculo, controlador Pure Pursuit, transporte por `frame_delta`, cenários, invariantes e renderizador. Foram acrescentadas correções de revisão estática e testes adicionais durante esta execução.

Não é correto declarar o Estágio 3 concluído: o ambiente desta execução não contém `cargo`, `rustc`, `rustfmt` ou `clippy-driver`. Os três comandos obrigatórios e a automação foram efetivamente tentados e todos falharam antes de compilar, pelo erro de ambiente `cargo: command not found` (código 127). Portanto, não há confirmação de compilação, Clippy, testes, métricas dos cenários, fuzz de 10.000 ticks ou imagens renderizadas/aprovadas.

Nenhuma tolerância ou limite da especificação foi relaxado para contornar esse bloqueio.

## 2. Auditoria do contrato congelado do Estágio 2

A documentação arquivada em `docs/ESTAGIO2_V2_STATUS.md` identifica o Estágio 2 v2 como aprovado/congelado. A comparação com `referencia-estagio2-v2` incluída no pacote mostrou:

- `crates/spider-core/src/body.rs`: idêntico à referência.
- `crates/spider-core/src/leg.rs`: idêntico à referência.
- `crates/spider-core/src/invariants.rs`: idêntico à referência.
- `crates/spider-core/src/gait.rs`: a única diferença funcional é `Simulation::apply_frame_delta` e seus testes associados.
- Nenhuma mudança foi feita nos parâmetros ou no scheduler da marcha durante a conclusão do Estágio 3.

Os cinco hashes Stage 2 mantidos sem alteração em `golden/stage2_hashes.txt` são:

| Cenário | Hash FNV-1a congelado |
|---|---|
| `walk.straight` | `09aa1a7ad9377fe5` |
| `walk.accelerate_stop` | `88147d0ba9779b53` |
| `walk.circle` | `fc5f7ba85e67fbf8` |
| `walk.spin` | `1775f6e2e2feed74` |
| `walk.zigzag` | `b6fb9e641774913f` |

**Limitações de proveniência encontradas:**

1. A exportação ZIP não contém diretório `.git`. Assim, não foi possível confirmar nem criar a tag `estagio2-v2` neste pacote.
2. `golden/stage2_hashes.txt` contém os cinco hashes de cenários, mas não contém um hash de fuzz. `out/reference/fuzz_determinism.txt` registra duas execuções Python de 10.000 ticks com hash `ce5392224ae58b69` e zero violações. Esse arquivo é explicitamente uma referência Python; não o copiei para o golden como se fosse um hash Rust oficial e não alterei os hashes congelados.
3. A espécie `generic` e `docs/DECISIONS.md` registram `foot_lookahead=0.18 s` como limitação conhecida. A documentação admite que o valor excede a meta de atraso médio ±4,5 px. Como o pedido desta execução declara o Estágio 2 já concluído e congelado, não alterei a marcha; registro a divergência documental para não a ocultar.

O teste `stage2_v2_walk_hashes_remain_frozen` está presente no workspace e recalcula em Rust os hashes dos cinco cenários. Ele não pôde ser executado nesta máquina.

## 3. Trabalho implementado/revisado no Estágio 3

- `geometry.rs`: retângulos, intervalos, recorte de segmentos, subtração de intervalos e `wrap_pi`.
- `world.rs`: zona segura derivada de `R_max`, margem de tela, trilhos axis-aligned, intervalos visíveis e oclusão por janelas de `z` superior; `DuplicateZ` rejeitado.
- `graph.rs`: nós em vértices, extremos e interseções; arestas somente em arcos visíveis; A* com heurística euclidiana e Dijkstra como oráculo.
- `navigation.rs`: comandos `Goal`, `Follow`, `Stop`; estados `Idle`, `Following`, `Turning`, `Reentering`, `Arrived`, `Blocked`; Pure Pursuit, desaceleração, vértices duros, giro geral e chegada.
- `apply_frame_delta`: translação atômica do corpo, anchors em stance, `start/end` em swing e caches IK; não altera os relógios, modos ou velocidades.
- `invariants.rs`: invariantes integradas independentes do núcleo Stage 2 para zona segura, pés na tela/`R_max`, teleporte, passo relativo, âncora de stance, erro transversal, giro estacionário e arestas de caminho.
- `scenario.rs`/CLI: pipeline integrado, métricas, 14 cenários positivos, caso negativo `z_tie_rejected` e fuzz com comparação A*/Dijkstra e duas execuções por seed.
- `render.rs`: mapas de mundo, overlay do caminho, gráficos de navegação, tira de quadros e contact sheet.
- `CLAUDE.md`, `DECISIONS.md` e `ESTAGIO3.md`: contratos e decisões documentados.

### Correções adicionais desta revisão

1. A invariante de pé apoiado agora compara apenas ticks em que a pata estava e permaneceu em stance. A transição stance→swing libera a âncora; stance→stance continua exigindo erro estritamente menor que `1e-9` após subtrair `frame_delta`.
2. Uma soltura explícita permanece em `Reentering`, mesmo quando o trilho visível mais próximo está a menos de `attach_dist=25 px`. Além disso, comandos iniciais `Goal`/`Follow` agora percorrem qualquer conector de comprimento positivo, inclusive abaixo de 25 px; `attach_dist` não permite anexação antecipada. Há testes específicos para os dois casos.
3. A validação do caminho dispensa somente o primeiro segmento quando seu comprimento coincide com o conector corpo→trilho medido; as arestas seguintes ainda precisam coincidir com trechos visíveis.
4. O grafo do snapshot atual é compartilhado por `issue_with_graph`, `update_with_graph`, `replan_or_reenter_with_graph`, chamadas internas de Pure Pursuit e troca de superfície. A suíte o reutiliza nos ticks sem alteração do mundo e o reconstrói uma única vez após agrupar as mudanças efetivas de janelas do tick.
5. `apply_frame_delta` mantém o teste determinístico de equivariância de 240 ticks e ganhou um `proptest` controlado pelo `PROPTEST_CASES=10000`. O teste de convergência Pure Pursuit também respeita essa variável.
6. A reentrada inicial também foi corrigida para não tratar proximidade dentro de `attach_dist` como contato já concluído. Um novo teste valida o conector positivo de 10 px.
7. O lookahead `Ld` usa `|v_real|`, enquanto `omega_des` usa `v_des`; um teste numérico verifica ambos, inclusive a partida com velocidade real zero.
8. As invariantes integradas agora são chamadas a cada tick nos cenários e no fuzz: posição do corpo, pés, `R_max`, passo relativo, suporte, teleporte, giro e erro transversal. `R_max` é verificado sem margem permissiva; os limites cinemáticos usam apenas tolerância numérica `1e-9`.

## 4. Toolchain real — saída bruta

Os comandos foram executados na raiz do projeto. Saídas exatas:

```text
$ cargo fmt --all -- --check
bash: line 1: cargo: command not found
EXIT_CODE=127

$ cargo clippy --workspace --all-targets --locked -- -D warnings
bash: line 1: cargo: command not found
EXIT_CODE=127

$ env PROPTEST_CASES=10000 cargo test --workspace --locked
env: 'cargo': No such file or directory
EXIT_CODE=127
```

A automação integral foi executada novamente após as últimas alterações:

```text
$ bash tools/run_stage3_checks.sh
===== 00_fmt_check =====
COMMAND: cargo fmt --all -- --check
tools/run_stage3_checks.sh: line 28: cargo: command not found
EXIT_CODE=127

===== 01_clippy =====
COMMAND: cargo clippy --workspace --all-targets --locked -- -D warnings
tools/run_stage3_checks.sh: line 28: cargo: command not found
EXIT_CODE=127

===== 02_tests_proptest_10000 =====
COMMAND: env PROPTEST_CASES=10000 cargo test --workspace --locked
env: 'cargo': No such file or directory
EXIT_CODE=127

===== 03_world_maps =====
COMMAND: cargo run --locked -p spider-world -- maps layouts/world --species species/generic.ron ...
tools/run_stage3_checks.sh: line 28: cargo: command not found
EXIT_CODE=127

===== 04_stage3_scenarios =====
COMMAND: cargo run --locked -p spider-world -- suite scenarios/world ... --fuzz-ticks 10000 --seeds 1,1592598566,464367618
tools/run_stage3_checks.sh: line 28: cargo: command not found
EXIT_CODE=127

===== stage2_render_accelerate_stop / circle / spin / straight / zigzag =====
Cada um dos cinco comandos `cargo run -p spider-render` terminou com:
tools/run_stage3_checks.sh: line 28: cargo: command not found
EXIT_CODE=127

RESULTADO: FAIL
SCRIPT_EXIT_CODE=1
```

A saída bruta completa de cada comando, incluindo todos os argumentos e códigos de saída, está nos arquivos `artifacts/stage3-run-20261208-191948/logs/*.log`. `metadata.txt` registra também `rustc`, `cargo` e `rustup` ausentes e `NO_GIT_METADATA`. Os diretórios de renderização foram criados, mas permaneceram vazios porque os binários não puderam ser compilados.

## 5. Matriz de cenários

Como nenhum binário Rust pôde ser compilado, todos os resultados numéricos abaixo permanecem **não medidos**. Não inferi métricas a partir dos fixtures nem do harness Python.

| Cenário | Execução | Violações | Erro transversal mediano/máximo | Folga mínima (par/tick) | Hash |
|---|---|---:|---:|---:|---|
| `rail_straight` | Não executado | N/M | N/M | N/M | N/M |
| `rail_corner_hard` | Não executado | N/M | N/M | N/M | N/M |
| `rail_corner_smooth` | Não executado | N/M | N/M | N/M | N/M |
| `rail_loop_window` | Não executado | N/M | N/M | N/M | N/M |
| `screen_border_loop` | Não executado | N/M | N/M | N/M | N/M |
| `rail_switch_T` | Não executado | N/M | N/M | N/M | N/M |
| `occluded_span` | Não executado | N/M | N/M | N/M | N/M |
| `window_drag` | Não executado | N/M | N/M | N/M | N/M |
| `switch_carried` | Não executado | N/M | N/M | N/M | N/M |
| `carried_then_occluded` | Não executado | N/M | N/M | N/M | N/M |
| `window_close` | Não executado | N/M | N/M | N/M | N/M |
| `maximized_window` | Não executado | N/M | N/M | N/M | N/M |
| `z_tie_rejected` | Não executado | N/M | N/M | N/M | N/M |
| `window_resize` (adicional) | Não executado | N/M | N/M | N/M | N/M |
| `window_fast_move` (adicional) | Não executado | N/M | N/M | N/M | N/M |
| Fuzz: 3 seeds × 10.000 ticks × 2 execuções | Não executado | N/M | N/M | N/M | N/M |

## 6. Desvios e limitações restantes

- **Curva suave física:** `rail_corner_smooth.ron` é atualmente uma trajetória reta. Existe teste cinemático sintético para uma virada de 15°, mas não há cenário físico integrado que exercite uma quina de até 20°. Com janelas e trilhos exclusivamente axis-aligned, as quinas físicas disponíveis são de 90°. Criar uma curva física de 15° exige ampliar explicitamente a geometria de superfícies, o que não foi feito por estar fora do modelo fechado.
- **Tag Git:** impossível verificar sem `.git` no ZIP.
- **Fuzz Stage 2:** referência Python repetível existe, mas o hash ainda não integra o arquivo golden oficial nem foi verificado em Rust nesta execução.
- **Métricas e imagens:** não produzidas; portanto, não foram submetidas à aprovação visual do usuário.
- **Toolchain:** compilação e execução integral em Fedora 43/Rust 1.100.1 ainda pendentes.

## 7. Definition of Done

| Critério | Situação nesta execução |
|---|---|
| Código de mundo, trilhos, grafo, navegação e integração escrito | Implementado como candidato |
| `apply_frame_delta` limitado ao núcleo permitido | Diff estático restrito a `gait.rs` (método e testes); demais arquivos do núcleo idênticos à referência |
| `cargo fmt --check` | Bloqueado: `cargo` ausente |
| `cargo clippy -D warnings` | Bloqueado: `cargo` ausente |
| `cargo test` com `PROPTEST_CASES=10000` | Bloqueado: `cargo` ausente |
| 15 cenários, invariantes e fuzz sem violações | Não verificado |
| Fuzz Stage 3 com hashes iguais em duas execuções | Não executado |
| Hashes congelados Stage 2 revalidados em Rust | Teste presente; não executado |
| Imagens geradas e aprovadas pelo usuário | Pendente |
| `SPEC`, `DECISIONS`, `ESTAGIO3` e `CLAUDE` atualizados | Atualizados no pacote; relatório acrescentado |

**Status final:** Estágio 3 está entregue como **candidato de implementação para validação**, não como `Done`. Declarar conclusão sem passar a toolchain e sem revisar as imagens contrariaria a Definition of Done e a regra de não mascarar falhas.

## 8. Próxima execução reproduzível

Em Fedora 43 com Rust 1.100.1, execute na raiz:

```bash
chmod +x tools/run_stage3_checks.sh
./tools/run_stage3_checks.sh
```

O script executa `fmt --check`, Clippy com `-D warnings`, `cargo test` com 10.000 casos, mapas, cenários, fuzz (3 seeds, 10.000 ticks e duas execuções por seed) e renderizações dos cinco cenários congelados do Estágio 2. Revise `summary.txt`, os logs, `scenario-summary.csv`, o contact sheet e os SVG/PNG antes de aprovar os checkpoints visuais.
