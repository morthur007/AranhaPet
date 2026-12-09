# Regras para a IA

- Escreva os testes ANTES da implementação e mostre-os falhando.
- Nunca afrouxe uma tolerância nem edite um snapshot sem avisar explicitamente.
- Nunca invente fórmula: use só as definidas em docs/SPEC.md (lei dos cossenos, FABRIK).
  Se precisar de matemática nova, pare e pergunte.
- Toda função geométrica nova ganha teste de propriedade e cenário visual.
- Sem unsafe, sem unwrap no core, sem dependências novas sem justificar.
- Ao terminar cada tarefa: rode fmt, clippy, testes e gere a contact sheet.
- Convenção de eixos: y para baixo, ângulo horário. Não mudar.
- Pé em `Stance` é imutável no mundo; a transição para `Swing` preserva a mesma posição no tick de decolagem.
- Joelho usa `bend` configurado por pata; validar os sinais opostos entre os lados com testes e snapshots.
- Gatilhos, fases e grupos de marcha vêm dos dados da espécie; nunca codificar patas por índices.
- Só um grupo pode fazer swing por vez; o grupo de suporte fica integralmente em stance.
- Toda invariante nova entra em `invariants.rs` e roda em todos os cenários de marcha.
- Não corrigir violação relaxando tolerância: reportar o tick e a causa provável.
- Ao fechar alterações, executar fmt, clippy, testes de 10.000 ticks e gerar os três relatórios visuais da marcha.

- No estágio 2, a ponta retornada pelo IK deve coincidir com `foot_world`; `reached=false` vira violação `ik_anchor_mismatch`.
- O gatilho de emergência também observa o limite interno do alcance, não apenas a extensão máxima.
- Não relaxar `segments_intersect`: se a geometria cruzar em curva/giro, ajustar dados da espécie e manter o teste.

- `foot_lookahead` é o lookahead da marcha, em segundos, e é configurado por espécie. Não compartilhar nome nem unidade com a navegação futura.
- Antes de congelar o Estágio 2, atraso médio em stance e fase medida precisam passar simultaneamente; não relaxar nenhum dos dois critérios.

## Regras adicionais — Estágio 3

- O navegador nunca move corpo nem patas: só entrega `(v_des, omega_des)` a `Simulation::step`.
- A mecânica do Estágio 2 v2 está congelada. No núcleo, só é permitida a adição `Simulation::apply_frame_delta` e seus testes em `gait.rs`.
- `apply_frame_delta` translada TODO estado em coordenadas mundiais: corpo, pés Stance/Swing, `start/end` de swing e caches IK. Não altera heading, velocidades, tick, clocks, cooldown ou modos; a operação é atômica.
- `foot_lookahead` (segundos, marcha) e `nav_ld_*` (pixels, navegação) são parâmetros diferentes.
- `screen_margin = ceil(R_max) + margin_extra`, com `R_max` calculado do centro do corpo; trilhos são recortados à zona segura.
- `z` de janelas é único; empate é `DuplicateZ`.
- Trilhos, nós e IDs usam vetores/ordenação determinística; não introduzir `HashMap` em caminhos que afetem hash/ordem.
- Pure Pursuit clássico: `kappa = 2*sin(alpha)/Ld`; vértice duro freia, para, gira e segue. Sem cortar canto.
- `gait_yaw_rate` limita a guinada parada e em movimento (0,08 rad/s em `generic`). Em movimento, aplicar o limite também a `v_des` para preservar a curvatura do Pure Pursuit. `max_omega` continua como teto do corpo.
- Na reentrada, um giro geral já iniciado alinha o corpo a menos de 5° antes de retomar o conector. O alvo de seguimento tem margem de 2 px para dentro da zona segura. A rota e o erro transversal continuam referenciados aos trilhos.
- A eficiência mínima de 0,8 é medida sobre a translação. Registrar também a eficiência total e o tempo de giro estacionário.
- Transporte de janela somente em `Following`, na superfície apoiada, dentro de `attach_dist` e abaixo de `max_frame_speed`; caso contrário, soltar para `World` e reentrar sem teleporte.
- Troca de superfície em interseção não altera qualquer coordenada mundial.
- Sem teleporte: todo deslocamento vem da cinemática ou de `frame_delta` explícito.
- Não relaxar limites, invariantes ou golden para passar testes; reportar causa e alternativas.
- Ao terminar: `cargo fmt --all -- --check`, Clippy com `-D warnings`, `PROPTEST_CASES=10000 cargo test --workspace --locked`, suite Stage 3, fuzz de 10.000 ticks por seed e artefatos visuais.

- No Estágio 3, toda invariante de mundo/navegação fica em `spider-world::invariants` e roda nos cenários e no fuzz; não alterar `spider-core::invariants` do Estágio 2.
- Um pé só precisa manter a âncora quando estava e continua em stance; a transição para swing encerra o apoio. Durante stance→stance, tolerância estrita `<1e-9` e apenas `frame_delta` pode deslocá-lo.
- O único segmento do caminho que não precisa coincidir com um trilho visível é o conector inicial de reentrada; todos os pontos do caminho permanecem na zona segura.
- Validar caminho visível e zona segura também no fuzz de mundo, não apenas nos cenários nomeados.

- Troca de suporte só com rota pedindo; histerese em dados, nunca constante solta.
- Nenhuma fórmula nova de limite de ω: usar só tabelas medidas (safe_omega).
- Todo cenário de giro ou canto roda nos dois sentidos.
- Eficiência medida no referencial da superfície; > 1 é bug.
- Vermelho só para violação.

## Exceção experimental — Estágio 2.1

- A autorização de Stage 2.1 permite instrumentar o núcleo e testar preferência de grupo em giro estacionário por API explícita. `Simulation::step` legado e golden Stage 2 v2 permanecem invariáveis.
- A preferência não interrompe swing, não ignora cooldown nem altera âncoras. Preparação e recuperação usam ticks normais.
- Os resultados são candidatos amostrados, nunca tabelas de runtime automáticas. O navegador continua legado até nova validação. Consulte docs/ESTAGIO2_1.md.

## Estágio 3.1 — candidato

- Núcleo/world em unidades canônicas; `px_per_u` somente em spider-bridge, sem conversão implícita ScreenVec2/CanonVec2.
- Todo campo numérico RON no registro dimensional. Normalização offline, nunca silenciosa; loader estrito exige R_max canônico. Wide históricos são somente experimentais.
- Envelope explícito usa COM fornecido, sem nova dinâmica; manter invariantes originais e exigir as adicionais. Mudança de esqueleto ou falha de envelope exige recertificação.
- Estado visual nunca lido pelo core; snapshots só com aprovação explícita. Preserve os 53 RON e hashes congelados. Gate em tools/run_stage31_checks.sh.

## Estágio 4 — cérebro em unidades canônicas

- Cérebro recebe somente unidades canônicas. Cursor e presas são definidos em pixels e convertidos pelo `Scale` em `spider-bridge`.
- Cérebro emite objetivos certificados através de `spider-runtime`. Evitar `Navigator::step_simulation`, que contorna o motor persistente.
- Cada tick tem uma fonte motora. Trocas entre navegador, `Face` e `Hold` passam por repouso observado.
- Velocidade e guinada dependem de tabelas medidas. `Run` exige certificação da marcha e da navegação.
- Utility usa curvas linear, quadrática, smoothstep ou degrau. Cérebro e ecossistema usam PRNGs separados da marcha.
- Esqueleto novo usa `CanonicalSpecies::load` e exige recertificação. Cada comportamento ganha cenário roteirizado e entrada no etograma. Habituação e valência ficam neutras até o Estágio 5.
