# SPEC: convenções do projeto

Este documento vem antes de qualquer código. Se algo aqui mudar, mude aqui primeiro.

## Eixos e ângulos
- x para a direita, **y para baixo** (igual à tela e ao SVG).
- Ângulo positivo é **horário na tela**. `from_angle(a) = (cos a, sin a)`; `a = atan2(y, x)`.
- `rotate(v, a)`: `x' = x·cos a − y·sin a`, `y' = x·sin a + y·cos a` (horário na tela).
- `cross(a, b) = a.x·b.y − a.y·b.x`. Com y para baixo, `cross > 0` significa que `b` está
  horário (na tela) em relação a `a`.
- Faixa canônica de ângulos: `(-π, π]` (`angle::normalize`).

## Bend (lado do cotovelo)
Olhando de `root` para `target`:
- `Bend::Left`: o cotovelo fica à esquerda na tela (anti-horário em relação à direção do alvo).
  Ombro = direção − acos(...). Invariante: `cross(joint − root, foot − root) > 0`.
- `Bend::Right`: cotovelo à direita (horário). Ombro = direção + acos(...).
  Invariante: `cross(joint − root, foot − root) < 0`.
- Cadeia totalmente esticada ou totalmente dobrada: `cross = 0`, o invariante não se aplica.

## Unidades e tempo
- Pixels lógicos, `f64` no núcleo. Converter para `f32` só na fronteira com a extensão.
- `dt` fixo de 1/60 s, sempre passado como parâmetro. O núcleo nunca lê relógio.

## Determinismo
- Sem `HashMap` onde a ordem de iteração importe (usar `Vec`/`BTreeMap`).
- Sem threads. PRNG próprio (`Pcg32`, PCG-XSH-RR 64/32), sem a crate `rand` no core.
- SVG: números com 2 casas decimais, ordem fixa de camadas.

## Lints (core)
`#![forbid(unsafe_code)]`, `clippy::unwrap_used`, `clippy::float_cmp` em deny.
Floats só são comparados com `approx_eq(a, b, tol)`.

## Fórmulas permitidas
1. **Lei dos cossenos** (2 ossos). `d = |target − root|`, com clamp em
   `[|l1 − l2| + eps, l1 + l2 − eps]`, `eps = 1e-9`.
   `cos(a) = (l1² + d² − l2²) / (2·l1·d)`, clamp em `[-1, 1]` antes do `acos`.
   `ombro = atan2(target − root) ∓ a` (Left: −, Right: +).
   `joint = root + from_angle(ombro)·l1`; `foot = root + dir·d_clamped`.
   `reached = (d_bruto ∈ [|l1−l2|+eps, l1+l2−eps])`.
   Alvo exatamente na raiz: direção `(1, 0)` por convenção, `d = |l1−l2|+eps`, `reached = false`.
2. **FABRIK** (cadeia de N pontos). Raiz fixa, comprimentos dos segmentos tirados da cadeia inicial.
   - Alvo além do alcance total: cadeia reta da raiz em direção ao alvo, 1 iteração.
   - Senão, repete: passada para trás (extremidade = alvo, cada ponto anterior a `len[i]` do seguinte
     na direção do seu antigo lugar), passada para frente (raiz = raiz fixa, idem no sentido oposto);
     para quando `|end − target| ≤ tolerance` ou `max_iters`.
   - Segmento de comprimento zero em pontos coincidentes: direção `(1, 0)`.

## Cenários e renderização
- Cenários em RON (`scenarios/**/*.ron`). Um arquivo pode expandir com `orbit: Some(N)`
  em N casos com o alvo girando em torno da raiz.
- Camadas (ordem): fundo/grade, superfícies, anéis de alcance, cadeia inicial, ossos, juntas, raiz,
  alvo, violações. Cores fixas definidas em `spider-render/src/svg.rs`.

## Estágio 2 — corpo e marcha (convenções normativas)

### Corpo
- Estado: `pos: Vec2`, `heading` (rad), `vel` longitudinal assinada (px/s) e `omega` (rad/s).
- Comando externo: `(v_desejada, omega_desejada)`; ele não escolhe patas nem fornece posições de pés.
- A aceleração linear é limitada por `max_accel`: `dv = clamp(v_desejada - vel, -max_accel·dt, +max_accel·dt)`.
- `omega` é limitado a `[-max_omega, +max_omega]`.
- Ordem de atualização: `vel/omega`, `pos += dir(heading)·vel·dt` usando o heading do início do tick, depois `heading = normalize(heading + omega·dt)`.
- `vel_world = dir(heading)·vel`, com `dir(a) = (cos a, sin a)`.

### Pata e cinemática
- Cada pata é identificada por `name`; hip e home são vetores no referencial do corpo.
- `hip_world = body.pos + rotate(hip_local, body.heading)` e `home_world = body.pos + rotate(home_local, body.heading)`.
- `Stance { foot_world }` mantém a âncora do pé absolutamente fixa no mundo. A transição `Stance -> Swing` conserva o mesmo ponto no tick de decolagem.
- `Swing { start, end, elapsed, duration, h_max }` usa `t = clamp(elapsed/duration, 0, 1)`, `s = t²·(3−2t)` e `foot = lerp(start,end,s)`. A altura gráfica é `h = 4·h_max·t·(1−t)`; ela não altera a cinemática 2D.
- O IK de cada pata reutiliza `two_bone_ik` do estágio 1, com `l1`, `l2` e `bend` configurados por espécie.
- Na espécie de referência `generic`, `l1=90 px` e `l2=80 px`: alcance máximo de 170 px e alcance mínimo geométrico de 10 px (mais `EPS` do IK). O alcance mínimo deve ser considerado ao validar alvos próximos ao quadril.
- O `bend` é uniforme por lado na espécie genérica: todas as patas L usam `Bend::Left`, todas as R usam `Bend::Right`; os lados são opostos. O teste também rejeita variação de bend dentro do mesmo lado.

### Marcha
- Grupos e associação pata→grupo vêm da espécie (`GaitGroup.leg_names` e `LegConfig.group`). Não há índices de pata codificados no controlador.
- A associação `group` é dado por pata. A ordem inicial do agendamento vem da ordem declarada em `gait.groups`; não existe `phase_offset` e nenhuma fase é aplicada ao agendamento. A fase relativa observada é medida após a execução, a partir dos ticks reais de entrada em swing (primeiro ciclo completo) e exibida como `φ_medida` no diagrama.
- Um único grupo pode estar em swing por vez. Um grupo só inicia quando todas as suas patas estão em stance e todas as patas fora dele também estão em stance. Assim o grupo de suporte permanece integralmente no chão.
- Uma pata em stance pede passo quando `distance(foot_world, home_world) > step_threshold`, quando entra na margem de emergência dos limites interno ou externo do alcance, ou quando o corpo está parado e o pé precisa recentrar (`settle_threshold`).
- Alvo preditivo em movimento: `end = home_world + vel_world·foot_lookahead`; `foot_lookahead` é um parâmetro por espécie expresso em segundos. Parado: `end = home_world`. O alvo é limitado ao alcance `[|l1−l2|+eps, l1+l2−eps]` a partir do quadril.
- O comprimento `distance(start,end)` também é limitado ao alcance máximo da pata. Configuração que não permita simultaneamente alvo alcançável e limite de passo é rejeitada, não corrigida silenciosamente.
- `base_duration = clamp(k/speed, swing_dur_min, swing_dur_max)`, com `speed = max(|vel|, |omega|·raio_máximo_da_pata)`. Em repouso, usa `swing_dur_max`.
- `smoothstep` tem derivada máxima `1.5`; portanto a duração é estendida, se necessário, para `1.5·step_length/max_foot_speed`. Se isso ultrapassar `swing_dur_max`, a configuração é reportada como inválida.
- Ao parar, os pés dos grupos convergem para `home_world`. O corpo permanece em apoio total quando todos ficam dentro de `settle_threshold`.
- O envelope do corpo é retangular no referencial local, com semi-comprimento e semi-largura declarados em `body_contour`; todo quadril deve estar dentro dele.
- O `home` de cada pata deve ficar entre 70% e 85% de `l1+l2` medidos a partir do quadril.
- Todo par de segmentos pertencente a patas vizinhas deve manter folga mínima de 6 px; cruzamento equivale a folga zero.

### Invariantes por tick
- Pé que estava em stance: `distance(previous_foot, current_foot) < 1e-9`, inclusive no tick de decolagem.
- Comprimentos `l1/l2` verificados por `check_two_bone` (mesma função do estágio 1); a ponta calculada pelo IK também deve coincidir com a âncora real do pé (`check_ik_foot_matches_anchor`). Um alvo inalcançável não pode deixar a pata visualmente desconectada do chão.
- Pelo menos quatro patas em stance e centro do corpo dentro do fecho convexo dos pés de stance.
- Segmentos de patas vizinhas declaradas em `neighbor_pairs` não se interceptam.
- `distance(start,end) <= l1+l2`; deslocamento por tick `<= max_foot_speed·dt`.
- Uma pata não faz duas transições em menos de `cooldown_ticks`.
- Todas as entradas e poses devem ser finitas.
- Hash FNV-1a de trajetória determinístico: tick, estado do corpo e pés/estado das patas em ordem estável.

### Geometria permitida no estágio 2
Além das fórmulas da seção anterior: rotação 2D, monociclo, `smoothstep`, interpolação linear, fecho convexo (monotone chain), ponto em polígono convexo e interseção de segmentos. Nenhuma física de contato ou dinâmica de superfície entra neste estágio.

### Dados e relatórios
- Espécies em `species/*.ron`; cenários de movimento em `scenarios/walk/*.ron`.
- CLI: `spider-render walk <cenario.ron> --out <diretorio>`.
- Cada execução gera diagrama temporal (stance/swing por pata), rastro superior (trajetória e pegadas), tira de seis posturas (hull de suporte e COM) e relatório textual com hash e violações. SVG é a fonte vetorial; PNG é gerado quando a feature `png` está ativa.

## Estágio 3 — Mundo, superfícies e navegação

### Mundo e trilhos
- `World` contém tela e janelas retangulares axis-aligned em pixels lógicos `f64`; o eixo Y cresce para baixo. Janelas são ordenadas deterministicamente por ID e seus valores `z` precisam ser únicos (`DuplicateZ` é erro de carga).
- `R_max = max_i(|hip_i| + l1_i + l2_i)` é calculado a partir da espécie. `screen_margin = ceil(R_max) + margin_extra`; a zona segura é a tela insetada por essa margem. Cada trilho é recortado à zona segura.
- Um trilho fechado representa a borda de uma janela (offset configurável) ou o contorno da zona segura da tela. É parametrizado por comprimento de arco `s`. Trechos cobertos por janela de z superior não são visíveis/caminháveis.
- Grafo contém vértices, extremos de intervalos visíveis e interseções reais. Arestas seguem apenas arcos visíveis entre nós adjacentes; um algoritmo de busca não pode inventar diagonais que cortem quinas.

### Navegação
- Estados: `Idle | Following | Turning | Reentering | Arrived | Blocked`. Comandos: `Goal{rail,s}`, `Follow{rail,dir}`, `Stop`.
- O navegador não altera `Body.pos` nem posições de patas. Ele entrega apenas `(v_des, omega_des)` a `Simulation::step`.
- Busca A* com heurística euclidiana; Dijkstra é usado somente como oráculo de teste.
- Pure Pursuit clássico: `Ld = clamp(nav_k_ld*|v_real|, nav_ld_min, nav_ld_max)`, `alpha = wrap_pi(atan2(target-pos)-heading)`, `kappa = 2*sin(alpha)/Ld`, `omega_des = clamp(v_des*kappa, -gait_yaw_rate, +gait_yaw_rate)`, com `v_real` medindo o lookahead e `v_des` comandando a velocidade angular para não travar na partida. Usa-se o comprimento de arco efetivo quando o próximo vértice duro ou o fim da rota encurta o lookahead.
- Em curvas, `v_des <= gait_yaw_rate/|kappa|`. Em vértice duro (virada > `vertex_turn_angle`), frear com `v² = 2*a_brake*d`, `a_brake=0.8*max_accel`, parar a até `vertex_tol`, girar no lugar até erro <5° e então prosseguir. Giro geral inicia acima de `turn_stop_angle` e termina abaixo de `turn_resume_angle`. Durante reentrada, a saída de um giro geral também exige erro <5° antes de retomar o conector.
- Nos dois ramos de `Turning`, `v_des = 0`. Com `|vel| < v_giro_max`, `omega_des = clamp(erro_de_rumo, -gait_yaw_rate, +gait_yaw_rate)`; acima disso, `omega_des = 0` até a frenagem longitudinal. `gait_yaw_rate` é parâmetro da espécie, em rad/s. `max_omega` continua apenas como teto aplicado pelo corpo.
- O alvo de seguimento é limitado ao interior da zona segura com margem de 2 px, quando o retângulo comporta essa margem. O recorte de trilhos, a rota e a referência do erro transversal continuam na zona segura original.
- Reentrada é um segmento reto do corpo ao trecho visível mais próximo, seguido pelo grafo/trilho; qualquer distância positiva exige percorrer esse conector (mesmo abaixo de `attach_dist`); não há teleporte.

### Referenciais e janelas móveis
- Referencial de apoio é `World` ou `Surface(window_id)`.
- `Simulation::apply_frame_delta(d)` translada todo o estado mundial do corpo e pernas sem alterar heading, velocidade, omega, tick, temporização de swing, modo ou cooldown. A operação é atômica e tem teste de equivariância.
- Só há transporte por janela quando o navegador está em `Following` nessa superfície, dentro de `attach_dist`, em movimento rígido com velocidade <= `max_frame_speed`, e a projeção continua visível. Resize, close, velocidade excessiva ou oclusão soltam para `World` e iniciam reentrada.
- Troca de superfície só ocorre em interseção compartilhada e dentro de `attach_dist`; as posições em mundo não mudam (`Delta=0`).

### Invariantes adicionais
- Erro transversal <= 10 px (reta e canto duro) ou <=15 px (cenário suave), conforme fixture.
- Corpo na zona segura, pés dentro da tela e `dist(foot, body)<=R_max`.
- Pé em stance permanece imóvel no referencial de apoio (<1e-9); passo e velocidade do pé continuam verificados no referencial relativo ao frame delta.
- `|Delta body| <= v_cruise*dt + |frame_delta|`; troca/soltura preserva coordenadas em mundo.
- Giro só com velocidade longitudinal < `v_giro_max`; todo trecho do caminho é visível/conectado e z são únicos.
- Cenários com estado final diferente de `Blocked` exigem eficiência de translação >=0,8. Calcula-se a distância mundial percorrida dividida pelo produto de `v_cruise` pelo tempo ativo, descontando do tempo os ticks de giro sem deslocamento longitudinal nem transporte. A eficiência total usa todo o tempo ativo. Ambas mantêm a distância transportada pela janela no numerador.
- Invariantes e hashes congelados do Estágio 2 continuam ativos.

### Matemática permitida no estágio 3
Comprimento de arco e projeção ponto-polilinha; subtração/interseção de intervalos 1D; normalização de ângulo (`wrap_pi`); clamp; Pure Pursuit clássico; A* com heurística euclidiana; lei de frenagem `v²=2*a*d`. Matemática adicional exige decisão explícita.

### Cenários e renderização
Os 15 arquivos em `scenarios/world/` cobrem reta, canto duro, curva suave, loop de janela, loop da tela, troca em T, oclusão, arraste, troca durante carga, oclusão durante carga, fechamento, janela maximizada, resize, movimento rápido e empate de z. `z_tie_rejected` é teste negativo esperado.
`spider-world maps` gera os quatro mapas de referência. `spider-world suite` gera `world_map`, `path_overlay`, `nav_plots`, tira de quadros, contact sheet, CSV e relatórios. Como os retângulos e suas bordas são axis-aligned, `rail_corner_smooth` não constitui uma curva física de 15°; o classificador suave é coberto por teste sintético. Uma superfície curva/rotacionada exige extensão separada do modelo. O fuzz integrado varia mundos/objetivos por 10.000 ticks, executa a marcha e compara A* com Dijkstra, repetindo cada seed para verificar determinismo.

## Estágio 3.1 (candidato)

Os valores antes chamados px na mecânica passam a ser
interpretados como unidades canônicas u; na escala 1
permanecem idênticos.

O desktop transforma pontos com uma transformação afim,
vetores livres e grandezas lineares apenas pelo fator,
nunca tempo/ângulos.

A entrada de produção é `spider_bridge::CanonicalSpecies`,
sem reescala silenciosa. Envelope é dado canônico adicional;
o núcleo original continua invariável.

Ver `docs/ESTAGIO3_1.md`, `SCALE_AUDIT.md`, `NAV_CONTRACT.md`.
Validação experimental pendente; não alterar goldens.
EOF
## Estágio 4 · preparação

O pipeline de janela, navegação e locomoção agora reside em `spider-runtime`. A fronteira de escala entrega mudanças em unidades canônicas. A fachada fornece custo de rota, eventos por tick, pace e estado de repouso para o futuro cérebro. `Run` usa 225,9 u/s no perfil generic validado a 60 Hz. Consulte `docs/ESTAGIO4.md` para a execução, resultados e pendências.
