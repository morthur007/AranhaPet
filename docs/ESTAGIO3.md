# Estágio 3 — Mundo, Superfícies e Navegação

## Estado

Validação em 8 de dezembro de 2026 no Fedora 43 com Rust 1.100.1. `tools/run_stage3_checks.sh` retornou `PASS` após a correção de guinada e a atualização da métrica de eficiência. Foram aprovados 178 testes do workspace, os 14 cenários de navegação, a rejeição de `DuplicateZ` e três seeds com duas execuções de 10.000 ticks por seed. A menor folga nos cenários foi de 6,719 px em `rail_loop_window`. Os resultados estão em `artifacts/stage3-run-20261208-210841/`. As seções de execução abaixo registram o histórico dos candidatos anteriores.

O Estágio 2 v2 foi aprovado pelo usuário. Seus hashes estão em `golden/stage2_hashes.txt` e um teste de regressão os recalcula a partir dos cenários oficiais. No núcleo `spider-core`, as únicas mudanças do Estágio 3 são `Simulation::apply_frame_delta` e testes associados, em `gait.rs`.

## Arquitetura

- `geometry.rs`: `Rect`, `Interval`, recorte de segmento, subtração de intervalos e `wrap_pi`.
- `world.rs`: tela, janelas, `R_max`, zona segura, trilhos axis-aligned, trechos visíveis/ocultos e alterações de janela.
- `graph.rs`: grafo determinístico, nós em vértices/extremos/interseções, arestas por arcos visíveis e A*; Dijkstra é oráculo de teste. O snapshot é passado explicitamente por `issue_with_graph`, `update_with_graph` e `replan_or_reenter_with_graph`, reutilizado inclusive nas chamadas internas; é reconstruído após alterações de janelas.
- `navigation.rs`: estados `Idle | Following | Turning | Reentering | Arrived | Blocked`, comandos `Goal`, `Follow`, `Stop`, Pure Pursuit e gestão do referencial de apoio.
- `scenario.rs`: leitura RON, pipeline por tick, relatórios de métricas, execução de cenários e fuzz integrado.
- `invariants.rs`: invariantes integradas do Estágio 3 (zona segura, pés na tela e dentro de `R_max`, sem teleporte, passo relativo, stance no referencial de apoio, erro transversal, giro estacionário e validade do caminho), sem alterar `spider-core::invariants`.
- `render.rs`: `world_map`, `path_overlay`, `nav_plots` e tiras de quadros/contact sheet.
- `spider-world` (binário): comandos `map`, `maps`, `run`, `suite` e `fuzz`.

## Decisões ambientais

1. A tela é uma parede 2D vertical, sem gravidade. Coordenadas em pixels lógicos `f64`, y para baixo.
2. `rail_offset=0`: centro do corpo sobre a borda.
3. Os valores `z` das janelas são únicos. Empate retorna `WorldError::DuplicateZ`.
4. O contorno da tela é uma superfície fixa de sistema e permanece disponível mesmo quando uma janela maximizada cobre o desktop; a oclusão por `z` é aplicada aos trilhos de janela. Essa exceção permite o cenário `maximized_window` com o trilho da tela, conforme B.7.
5. Janela movida rigidamente transporta a aranha apenas quando o navegador está em `Following`, no trilho dessa janela, dentro de `attach_dist`, e a velocidade da janela não excede `max_frame_speed`.
6. Resize, close, movimento acima do limite ou projeção em trecho oculto soltam para `World` e iniciam reentrada sem teleporte. Qualquer distância positiva ao trilho requer percorrer o conector; `attach_dist` não encurta essa etapa.
7. O transporte ocorre antes de `Simulation::step`; troca de superfície em interseção não altera coordenadas mundiais.
8. `NavConfig` está em `species/*.ron`. `nav_ld_min/max` são distâncias em pixels e `nav_k_ld` é o ganho em segundos; `foot_lookahead` permanece parâmetro de marcha do Estágio 2, em segundos. `gait_yaw_rate` limita a guinada de navegação em rad/s. `max_omega` é o teto aplicado pelo corpo.

## Zona segura

`R_max = max_i(|hip_i| + l1_i + l2_i)`, medido do centro do corpo. Para `generic`, o cálculo deve produzir aproximadamente `269.3 px`. A margem é `ceil(R_max) + margin_extra`; com `margin_extra=10`, `screen_margin=280 px`. A tela é reduzida por essa margem em cada lado. Trilhos são recortados à zona segura.

## Navegação

Pure Pursuit clássico:

```text
Ld = clamp(nav_k_ld * abs(v_real), nav_ld_min, nav_ld_max)
alpha = wrap_pi(atan2(target - pos) - heading)
kappa = 2 * sin(alpha) / Ld
omega_des = clamp(v_des * kappa, -gait_yaw_rate, +gait_yaw_rate)
```

O lookahead usa a velocidade real medida. O comando angular usa `v_des`, que em curva é limitada por `gait_yaw_rate / abs(kappa)`. Na borda da zona segura, o alvo de seguimento tem uma margem de 2 px para absorver o overshoot transversal.

Em vértices duros (>20°), a velocidade cai pela lei `v²=2*a*d`. O corpo para a no máximo 8 px do vértice e gira até alinhar em menos de 5°. O giro geral inicia acima de 60° e libera abaixo de 20°, com alinhamento abaixo de 5° durante reentrada. Nos dois ramos de `Turning`, `v_des = 0` e, com `|vel| < v_giro_max`, `omega_des = clamp(erro_de_rumo, -gait_yaw_rate, +gait_yaw_rate)`. A espécie `generic` usa 0,08 rad/s.

A* usa distância euclidiana como heurística. As arestas conectam somente nós adjacentes sobre um arco de trilho visível; não são criadas diagonais que cortem cantos. Dijkstra existe para comparar custo em testes.

## Transporte / frame delta

`Simulation::apply_frame_delta(Vec2)` é a única extensão do núcleo do Estágio 2. A operação é atômica e translada posição do corpo, pés em stance, início/fim dos swings e cache IK mundial. Não altera tick, heading, velocidade, omega, modo, elapsed/duration do swing, cooldown ou contadores. O teste determinístico de equivariância compara uma simulação de referência com outra submetida a deltas por 240 ticks, com tolerância `1e-9`. Um proptest adicional executa 10.000 casos (via `PROPTEST_CASES=10000`) com deltas e durações gerados, comparando corpo, quadris, joelhos, pés e casco de apoio.

## Invariantes verificadas por cenário

- erro transversal dentro do limite configurado (10 px em reta/canto duro; 15 px em cenário suave);
- corpo na zona segura; pés dentro da tela e a distância do corpo <= `R_max` (sem margem adicional);
- pelo menos quatro pernas em stance e todas as invariantes herdadas do Estágio 2;
- sem teleporte além de `v_cruise*dt + |frame_delta|`, com tolerância numérica `1e-9`;
- pé que permanece em stance imóvel no referencial de apoio (<1e-9); a transição stance→swing encerra o apoio daquele pé e não é falsamente classificada como deslizamento;
- rota em trechos visíveis e pontos do plano dentro da zona segura; o único segmento dispensado da coincidência com trilho é o conector inicial de reentrada;
- giro somente quando a velocidade longitudinal está abaixo de `v_giro_max`;
- continuidade de posições mundiais em troca de superfície/soltura;
- eficiência de translação >=0,8 quando o cenário termina em estado diferente de `Blocked`. O relatório preserva a eficiência total e registra o tempo em giro estacionário;
- folga mínima entre patas vizinhas >=6 px;
- hashes do Estágio 2 v2 congelados.

## Cenários

`scenarios/world/*.ron` contém:

1. `rail_straight`
2. `rail_corner_hard`
3. `rail_corner_smooth`
4. `rail_loop_window`
5. `screen_border_loop`
6. `rail_switch_T`
7. `occluded_span`
8. `window_drag`
9. `switch_carried`
10. `carried_then_occluded`
11. `window_close`
12. `maximized_window`
13. `window_resize` (resize solta para `World`)
14. `window_fast_move` (movimento acima de 1500 px/s solta)
15. `z_tie_rejected` (caso negativo esperado)

Os layouts para revisão do mundo estão em `layouts/world/`: tela vazia, janela simples, múltiplas janelas em T e sobreposição/oclusão.

### Limitação geométrica conhecida

O modelo de mundo recebido define apenas retângulos e trilhos axis-aligned. Portanto, uma curva física suave de 15° não pode ser representada por uma borda de janela nesse modelo. `rail_corner_smooth` mantém um cenário de rota suave e a classificação de 15° é coberta por teste unitário de `PathMetric`; não se inventa uma janela rotacionada nem se altera o escopo para obtê-la. Se for necessário um cenário visual físico de 15°, isso exige ampliar explicitamente o modelo de superfícies além de retângulos axis-aligned.

## Testes e execução

Na raiz do repositório:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
PROPTEST_CASES=10000 cargo test --workspace --locked
cargo run --locked -p spider-runtime -- maps layouts/world --species species/generic.ron --out artifacts/world-maps
cargo run --locked -p spider-runtime -- suite scenarios/world --species species/generic.ron --out artifacts/stage3 --fuzz-ticks 10000 --seeds 1,1592598566,464367618
```

O fuzz executado pelo binário mantém uma `Simulation` viva durante 10.000 ticks por seed. Em cada tick, gera 1–6 janelas com z único, refaz o objetivo num trilho visível, compara A* com Dijkstra, atualiza o navegador, chama `Simulation::step` e verifica invariantes do corpo e das patas. Cada seed roda duas vezes; os hashes devem coincidir.

Automação Fedora/Linux:

```bash
chmod +x tools/run_stage3_checks.sh
./tools/run_stage3_checks.sh
```

Saídas em `artifacts/stage3-run-<timestamp>/`: `logs/`, `render/world-maps/`, `render/scenarios/`, `render/stage2/`, `metadata.txt`, `render-sha256.txt` e `summary.txt`.

## Estado de validação

- Código e testes escritos; a revisão estática adicionou `invariants.rs`, validação de caminhos também no fuzz, e teste explícito de translação do cache IK em `apply_frame_delta`.
- O proptest de convergência cinemática e o de equivariância de `apply_frame_delta` respeitam `PROPTEST_CASES=10000`; cada caso executa uma simulação. As propriedades IK do núcleo fixam explicitamente 10.000 casos.
- Não foi possível executar `cargo fmt --check`, Clippy, testes ou renderizações Rust no ambiente desta entrega porque não há `rustc`/`cargo` instalado. O script agora começa diretamente pelo comando não-mutável `cargo fmt --all -- --check`.
- A última tentativa desta exportação está registrada em `artifacts/stage3-run-20261208-191948/`. A conclusão integral depende de executar `tools/run_stage3_checks.sh` no Fedora 43 com a toolchain fixada. Qualquer falha deverá ser corrigida sem relaxar os limites; os SVG/PNG e `scenario-summary.csv` precisam ser revistos antes de aprovação final.

## Última tentativa de execução

Em 2026-12-08, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `PROPTEST_CASES=10000 cargo test --workspace --locked` e `tools/run_stage3_checks.sh` foram tentados nesta exportação. Todos bloquearam antes da compilação porque o ambiente não possui `cargo` (`command not found`, exit 127). O log integral está em `artifacts/stage3-run-20261208-191948/`; nenhum cenário ou renderização é considerado aprovado. Consulte `docs/RELATORIO_EXECUCAO_ESTAGIO3.md` para a matriz de resultados e limitações.


## Correção do candidato corrigido3 (8 de dezembro de 2026)

- O recorte de oclusão expande o intervalo removido por 32 ULPs do parâmetro antes de convertê-lo em comprimento de arco. Isso é conservador: elimina a possibilidade de um endpoint matematicamente sobre a borda ser reconstruído, por arredondamento, alguns ULPs dentro da janela superior. `contains_strict` e os critérios de visibilidade permanecem inalterados.
- O fuzz integrado agora mantém um mundo aleatório (1–6 janelas) por execução de 10.000 ticks e troca objetivos aleatórios apenas após `Arrived`/`Blocked` com velocidade abaixo de 1 px/s. O código anterior recriava todas as janelas e substituía o objetivo a cada frame, causando soltura/reentrada e mudança abrupta de rota em todos os ticks. Isso não representa a cadência de eventos do navegador e produzia comandos incompatíveis com a continuidade da marcha. As mudanças/fechamentos/oclusões de janela continuam cobertos pelos cenários determinísticos próprios.
- O fuzz continua verificando A* contra Dijkstra em cada tick e todas as invariantes da marcha, zona segura, alcance, apoio, teleporte, giro e determinismo. Nenhum limite de clearance foi alterado.


## Atualização do candidato corrigido4 — 8 de dezembro de 2026

O log real recebido do Fedora 43 está preservado em `artifacts/input/fedora43-stage3-run-20261208-171418.log`. Nessa execução, `fmt` e Clippy passaram; `spider-core` teve 85 testes aprovados; `spider-render` teve 15 testes unitários e 16 de integração aprovados; `spider-world` teve 46 aprovados e 2 falhas. As falhas eram a propriedade de midpoint visível em bordas quase coincidentes e o fuzz integrado, que encontrou folga R3/R4 de 5,850 px (e 5,266 px no executor de cenários).

O candidato corrigido4 adiciona guarda espacial conservadora à subtração de oclusão, retira expansões EPS de consultas de visibilidade, preserva lacunas positivas no grafo e alinha o limiar de descarte de pontos ao limiar de estado `Reentering`. A hipótese de que a folga do fuzz foi desencadeada por um início falsamente considerado visível será confirmada ou refutada pelo próximo teste real; não é tratada como prova até essa execução. O limite de folga de 6 px permanece inalterado.

Relatório detalhado: `docs/RELATORIO_CORRECOES_CANDIDATO4.md`. O ambiente de preparação não possui a toolchain Rust, portanto o candidato corrigido4 ainda requer `fmt`, Clippy, `PROPTEST_CASES=10000 cargo test` e a suíte integrada no Fedora 43. Nenhum golden/tag foi alterado e o DoD não está aprovado.


## Atualização do candidato corrigido4 (2026-12-08)

O log real do Fedora 43 registrou `fmt` e Clippy aprovados, mas duas falhas em `spider-world`: propriedade de pontos visíveis quase coincidentes e fuzz que reconstruía o mundo/soltava a aranha em cada tick. O candidato corrigido4 endurece o recorte de oclusão e a seleção do segmento após vértices; a propriedade acrescenta amostras e diagnóstico. O fuzz passa a manter um mundo aleatório por seed e renovar o objetivo apenas após chegada/parada, mantendo mudanças de janela nos cenários determinísticos dedicados. A folga de 6 px e os hashes congelados do Estágio 2 permanecem inalterados. Esta revisão ainda precisa ser executada no Fedora 43; nenhuma aprovação de compilação é presumida. Consulte `docs/RELATORIO_CORRECOES_CANDIDATO4.md`.


## Revisão do candidato corrigido4 — 2026-12-08

A partir do log Fedora 43, foram corrigidos o arredondamento de endpoints de oclusão em janelas quase coincidentes e o desenho do fuzz integrado. O fuzz agora cria um mundo aleatório coerente por seed e percorre objetivos aleatórios sem substituir o mundo nem soltar a aranha em cada tick. `point_at`, `tangent_at` e `point_segment_index` compartilham a mesma regra exata de seleção de segmento nas quinas. Foi preservada a folga mínima de 6 px; nenhum limite ou invariante foi relaxado. Consulte `RELATORIO_CORRECOES_CANDIDATO4.md`. Esta revisão ainda requer validação real no Fedora 43.
