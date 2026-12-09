# SCALE_AUDIT — independência de escala antes do Estágio 4

Baseline: `morthur007/AranhaPet@4a7707eaa5752fa9088658e481cfa34b65291374` (HEAD confirmado). Auditoria estática; nenhuma alteração nos fontes, RON, golden, snapshots ou repositório remoto. Complemento: `NAV_CONTRACT.md`.

## 1. Escopo, notação e critério

A árvore Git recursiva foi consultada e não estava truncada. Foram inspecionados os módulos de `crates/spider-core/src`, `crates/spider-world/src`, `crates/spider-render/src` e todos os 53 RON de espécies, layouts e cenários. A auditoria semântica abaixo cobre as constantes operacionais, as tolerâncias de algoritmos/invariantes, os valores de configuração e dados de cenário, inclusive o fuzz em `src`. Constantes de apresentação SVG são segregadas; literais arbitrários de casos unitários embutidos em `#[cfg(test)]` e atributos de estilo SVG não foram classificados ocorrência por ocorrência. Inclui referências aos gates Python para não perder a margem de 8 px. Não é um AST tipado nem uma prova formal de completude de todos os literais numéricos. Nenhuma simulação nova foi executada.

Use `lambda > 0` para o fator de escala (o enunciado usa k); não confundir com o campo `gait.k`. `L` significa unidade de comprimento hoje denominada px, `T` segundos. Coordenadas, comprimentos, velocidades L/T e acelerações L/T² multiplicam por lambda com T fixo; produtos vetoriais entre deslocamentos L² por lambda²; curvatura L⁻¹ divide por lambda. Ângulos, omega, dt, clocks, ticks, proporções e contagens não mudam.

Classificação:

- **A-config:** absoluto em configuração RON (ou input); equivariância quebra se deixado fixo, mas a transformação dimensional correta elimina esse obstáculo.
- **A-fonte:** absoluto no código; escalar somente geometria/velocidade/RON não resolve, exige escala explícita ou coordenadas internas canônicas.
- **D:** derivado de entradas; homogeneidade ideal indicada. Se contém piso, arredondamento ou mistura de dimensões, indicado como **D+ A**.
- **N:** adimensional/tempo/ângulo, não escalar.
- **V:** visual/apresentação, não altera decisão física. Pode quebrar a semelhança visual, não a equivariância da simulação.
- **F:** input de fixture/fuzz ou limiar de relatório; precisa ser transformado no ensaio equivalente, mas não é um parâmetro universal do pet.

As referências usam os caminhos relativos à raiz e linhas na baseline. `C/` = `crates/spider-core/src/`, `W/` = `crates/spider-world/src/`, `R/` = `crates/spider-render/src/`. Números idênticos não são necessariamente a mesma constante física.

## 2. Configuração das espécies — todos os campos dimensionais

Arquivos `species/generic.ron`, `generic_swapped.ron`, `generic_wide10.ron`, `generic_wide20.ron`: os quatro contêm os mesmos parâmetros abaixo, salvo os quadris traseiros indicados na tabela. `generic_swapped` muda a ordem dos grupos; não muda nenhuma medida. As variantes wide são alterações anatômicas localizadas, não transformações uniformes.

| Campo / linha em species/*.ron | Valor original | Unidade | Uso | Tipo / efeito sob escala |
|---|---:|---|---|---|
| `nav.v_cruise` (4) | 45 | L/T | Teto de comando de marcha; denominador de eficiência | A-config; ×lambda; fixo quebra |
| `nav.nav_ld_min` (5) | 40 | L | Limite inferior de lookahead de rota; limiar de reancoragem de laço e parâmetros do fuzz | A-config; ×lambda; fixo quebra |
| `nav.nav_ld_max` (6) | 120 | L | Limite superior do lookahead | A-config; ×lambda; fixo quebra |
| `nav.nav_k_ld` (7) | 1.5 | T | Multiplica velocidade medida em `Ld=clamp(nav_k_ld*abs(v),min,max)` | N; fixo correto |
| `nav.vertex_tol` (9) | 8 | L | Captura antiga/borda/reentrada, reserva de frenagem, limite para reancorar Follow, teto do raio interior preciso | A-config; ×lambda; fixo quebra |
| `nav.goal_tolerance` (12) | 6 | L | Chegada e reserva de frenagem no Goal | A-config; ×lambda; fixo quebra |
| `nav.attach_dist` (13) | 25 | L | Elegibilidade de apoio, transferência, manutenção de superfície, reentrada | A-config; ×lambda; fixo quebra |
| `nav.max_frame_speed` (14) | 1500 | L/T | Velocidade máxima de transporte da janela; acima solta | A-config; ×lambda; fixo quebra |
| `nav.max_accel` (15) | 180 | L/T² | BodyLimits; frenagem do corpo e do navegador | A-config; ×lambda; fixo quebra |
| `nav.v_giro_max` (18) | 1 | L/T | Limiar de baixa velocidade do navegador, giro legado e invariante; ainda usado para alinhamento a baixa v | A-config; ×lambda; fixo quebra; default fonte também existe |
| `body_contour.half_length` (20) | 110 | L | Meio comprimento; validação de quadris, desenho | A-config geométrico; ×lambda |
| `body_contour.half_width` (20) | 50 | L | Meia largura; validação de quadris, desenho | A-config geométrico; ×lambda |
| `legs[].hip` (22–29) | ver tabela | L | Posição local de articulação | A-config geométrico; ×lambda |
| `legs[].home` (22–29) | ver tabela | L | Posição local de repouso | A-config geométrico; ×lambda |
| `legs[].l1` (22–29) | 90, todas | L | Primeiro osso | A-config geométrico; ×lambda |
| `legs[].l2` (22–29) | 80, todas | L | Segundo osso | A-config geométrico; ×lambda |
| `legs[].step_threshold` (22–29) | 18, todas | L | Gatilho normal do passo por afastamento do home | A-config; ×lambda; fixo quebra seleção/timing |
| `gait.foot_lookahead` (36) | 0.18 | T | Previsão linear `home + vel_world*foot_lookahead` | N; fixo correto |
| `gait.k` (37) | 10 | **L** | Duração base do swing `k / speed` antes do clamp; `speed=max(abs(v),abs(omega)*max_home_radius)` | A-config; ×lambda; fixo quebra duração inclusive giro parado |
| `gait.swing_dur_min/max` (38–39) | 0.14 / 0.38 | T | Clamp de duração | N; fixo correto |
| `gait.h_max` (40) | 18 | L | Altura máxima de swing no modelo/desenho | A-config; ×lambda; fixo quebra altura, não necessariamente movimento XY |
| `gait.max_foot_speed` (41) | 900 | L/T | Limita duração e deslocamento por tick do pé | A-config; ×lambda; fixo quebra |
| `gait.emergency_margin` (42) | 8 | L | Antecipação de alcance mínimo/máximo | A-config; ×lambda; fixo quebra |
| `gait.settle_threshold` (43) | 0.35 | L | Recentrar parado; diagnóstico settled | A-config; ×lambda; fixo quebra fase de entrada |

Geometria explícita (x,y), em L, `generic`, `generic_swapped`; wide só altera x de L4/R4 conforme última coluna:

| Pata | hip | home | l1/l2 | step_threshold | x hip wide10 / wide20 |
|---|---|---|---|---:|---|
| L1 | (90,-42) | (190,-145) | 90/80 | 18 | 90/90 |
| L2 | (30,-42) | (95,-145) | 90/80 | 18 | 30/30 |
| L3 | (-30,-42) | (-95,-145) | 90/80 | 18 | -30/-30 |
| L4 | (-90,-42) | (-190,-145) | 90/80 | 18 | -96/-102 |
| R1 | (90,42) | (190,145) | 90/80 | 18 | 90/90 |
| R2 | (30,42) | (95,145) | 90/80 | 18 | 30/30 |
| R3 | (-30,42) | (-95,145) | 90/80 | 18 | -30/-30 |
| R4 | (-90,42) | (-190,145) | 90/80 | 18 | -96/-102 |

Parâmetros angulares invariantes: `vertex_turn_angle=20°`, `turn_stop_angle=60°`, `turn_resume_angle=20°`, `max_omega=1.2 rad/s`, `gait_yaw_rate=0.08 rad/s`. `cooldown_ticks=2`, grupos, nomes e pares vizinhos invariantes. `species/navigation/support.ron`: `exit_radius_factor=1.5` (N), `min_dwell_ticks=60` (N); raio derivado 25*1.5=37.5 L (D; escala se attach_dist escala). Não existe segundo raio absoluto de histerese.

| Arquivo | Campo | Valor | Uso / escala |
|---|---|---:|---|
| `species/motor/generic.ron` (7) | `prepare_home_tolerance` | 1e-9 L | A-config; ×lambda; validação em motor.rs tem teto absoluto, ver seção 3 |
| `species/turn/generic.ron` (7) | `prepare_home_tolerance` | 1e-9 L | A-config experimental; ×lambda |
| `species/yaw/generic.ron`, `generic_swapped.ron`, `generic_wide10.ron`, `generic_wide20.ron` (6–9) | `moving[].speed` | 15,25,35,45 L/T em todos | A-config; ×lambda, inclusive último valor de cobertura; fixar bins muda a escolha do limite angular |

As taxas CW/CCW das tabelas são rad/s, não px/s. Permanecem iguais: generic stationary .01/.01, moving max .06, células CW/CCW .3/.06, .08/.08, .3/.12, .3/.12; swapped .01/.01, max .06, células .06/.3, .08/.08, .12/.3, .12/.3; wide10 stationary .06/.06, max .12, células .3/.12, .3/.12, .3/.12, .3/.2; wide20 stationary .06/.06, max .2, células .3/.2, .3/.3, .3/.3, .3/.3. `max_stationary_omega=.30`, `alignment_tolerance_rad=1e-6`, preparação/recuperação 300 ticks, grupos A/B: invariantes. Não substituir automaticamente a célula estacionária da tabela antiga por .30, pois a função moving_limit a utiliza perto de zero.

## 3. Constantes em `src`: mecânica, IK, motor e invariantes

| Arquivo:linha | Valor / unidade efetiva | Uso | Tipo / equivariância |
|---|---|---|---|
| C/gait.rs:15, 209–225, 825–845, 880–925 | `INVARIANT_TOL=1e-9` L | Hip dentro do contorno, comprimento de passo, deslocamento, alcance, comprimentos de ossos, coincidência IK/âncora | A-fonte; ×lambda nos usos de comprimento; fixo quebra |
| C/gait.rs:218–221 | mesmo `INVARIANT_TOL=1e-9` N | Tolerância da razão `dist(hip,home)/(l1+l2)` | N; NÃO escalar este uso |
| C/gait.rs:925–927; C/invariants.rs:228–254; C/geometry.rs:60–80 | mesmo `INVARIANT_TOL=1e-9` L² | Teste de centro dentro do fecho por cross | A-fonte; ×lambda²; misturar com L quebra mesmo após escalar a constante uma vez |
| C/gait.rs:223–224 | 1e-6 L | Margem de alcance inicial `abs(l1-l2)+eps`, `l1+l2-eps` | A-fonte; ×lambda; fixo quebra |
| C/gait.rs:402,422,438,469,632,717 | 1e-8 L/T | Velocidade linear considerada parada; validação de APIs de giro, settle, moving | A-fonte; ×lambda; fixo quebra |
| C/gait.rs:761,769 | 1e-8 L/T | Limiar para duração `gait.k/speed` e alvo de swing com lookahead | A-fonte; ×lambda; fixo quebra |
| C/gait.rs:424,472,633,717 | 1e-8 rad/T | Limiar angular de parada/movimento | N; não escalar |
| C/gait.rs:710,733,811 | 1e-9 L | Guarda de alcance interno; emergência e clamp do alvo | A-fonte; ×lambda; fixo quebra |
| C/leg.rs:127–129 | 1e-9 L | `max_reach=l1+l2-1e-9` | D+A; ×lambda na guarda |
| C/ik/two_bone.rs:6,44–50 | `EPS=1e-9` L | Clamp de alcance IK, degeneração `lo>hi`, flag reached | A-fonte; ×lambda; fixo quebra |
| C/geometry.rs:4,17 | `GEOM_EPS=1e-9` L | Unificar pontos do fecho convexo por distância | A-fonte; ×lambda |
| C/geometry.rs:4,31,44 | mesmo `GEOM_EPS=1e-9` L² | Remover pontos colineares do fecho por cross | A-fonte; ×lambda² |
| C/geometry.rs:82–116,133 | mesmo valor na `segment_distance -> segments_intersect` | Limite de orientação cross (L²) e limites de caixa `on_segment` (L) | A-fonte; precisa separar L/L² |
| C/invariants.rs:140 | 1e-6 L² | `check_bend_side`, ignora magnitude de cross abaixo de min_cross | A-fonte; ×lambda²; pode alterar validação de joelho |
| C/gait.rs:954; W/scenario.rs:944 | 6 L | Limite mínimo entre segmentos vizinhos (core) e gate duplicado de cenário | A-fonte; ×lambda; se não escalar reprova aranha pequena mesmo perfeitamente semelhante |
| C/gait.rs:955 | 1e-8 L | Tolerância de comparação da folga `gap+tol<min` | A-fonte; ×lambda |
| C/gait.rs:964; C/geometry.rs:82–116 | 1e-8 L / L² | Teste de cruzamento de segmentos | A-fonte; separar unidades; ×lambda / ×lambda² |
| W/motor.rs:5,179 | `STOP_EPS=1e-8` L/T | Condição de frenagem antes do giro | A-fonte; ×lambda |
| W/motor.rs:5,29,33,164 | mesmo STOP_EPS (rad/T e rad) | Validação de limite de yaw, tolerância de heading, direção de giro | N; separar velocidade linear de angular e ângulo, não escalar estes usos |
| W/motor.rs:27 | 1e-9 L | Teto absoluto de `prepare_home_tolerance` em validate | A-fonte; **escalar só o RON falha para lambda>1** |
| W/motor.rs:69–73,96 | tolerância home configurada, comparada a settle_threshold | Validação e prontidão, derivado de input | D; homogêneo se ambos escalados, sujeito ao teto acima |
| W/invariants.rs:11,59,94,111,145–146 | `SUPPORT_FRAME_TOLERANCE=1e-9` L | Âncoras após frame_delta, deslocamento corpo/pé e identificação do conector | A-fonte; ×lambda; não afrouxar normalizado |
| W/invariants.rs:125 | 1e-8 rad/T | Omega considerado zero na checagem de giro | N; fixo correto |
| R/scene.rs:10,141,185 | `CHECK_TOL=1e-9` L | Checagem de ossos/raiz/alvo em cenas IK e FABRIK | A-fonte de validação (não só visual); ×lambda |
| C/ik/fabrik.rs:28–77 | tolerance passada pelo chamador (RON .001 ou .01 L) | Critério de convergência | A-config; ×lambda, ou o número de iterações pode mudar |

Observações: o `1e-12` em C/gait.rs:519,839 é tolerância de **tempo** para conclusão/duração de swing, não px. `0.70/0.85` são razões de home/alcance, `MINIMUM_STANCE=4` contagem, `1.5` da derivada máxima do smoothstep é N. `gait.h_max` não é espessura dos segmentos na checagem de colisão XY. `check_two_bone`, `check_chain`, `check_reached`, `check_leg_reach`, `check_hip_inside_body_contour`, `check_step_length`, `check_step_speed` recebem tolerâncias lineares; o uso em cross exige tipo diferente. `Body::update` não possui valor físico absoluto interno de velocidade/aceleração; usa limites de entrada, dt e clamp; 0 é fixo sob qualquer lambda.

## 4. Constantes em `src`: navegador e mundo

| Arquivo:linha | Valor / unidade | Uso | Tipo / equivariância |
|---|---|---|---|
| W/navigation.rs:8 | `EPS=1e-9` L | Comparações de arco, caminho vazio, liberação de vértice, visibilidade, igualdade de projeção, suporte, anexação de nó, segment length, denominador Ld | A-fonte; ×lambda nos usos L |
| W/navigation.rs:751,770 | mesmo EPS=1e-9 L⁻¹ | Teste de curvatura antes de impor limite de velocidade | A-fonte; **÷lambda**; não compartilhar com EPS de comprimento |
| W/navigation.rs:9,367,403,1097 | `PATH_POINT_EPS=1e-8` L | Criação de conector real, coincidência com nó de suporte | A-fonte; ×lambda |
| W/navigation.rs:1416 | 1e-8 L | `push_unique` descarta pontos próximos da polilinha | A-fonte; ×lambda |
| W/navigation.rs:10,16–20,729–733 | `SCREEN_STEERING_INSET=2` L | Recuo do alvo PP e teste se vértice está no interior preciso; condiciona reancoragem do laço | A-fonte; ×lambda; muda classificação interior/borda se fixo |
| W/navigation.rs:14,586–607,682–684 | `INTERIOR_CORNER_CAPTURE_PX=0.05` L | Raio de captura `min(vertex_tol,.05)`; deslocamento da busca de arco para conservar liberação do vértice | A-fonte; ×lambda; fixo quebra captura |
| W/navigation.rs:23 | 1e-8 L/T | Limiar para iniciar/finalizar giro com motor habilitado | A-fonte; ×lambda |
| W/navigation.rs:547 | 1e-6 L | Follow terminado sem continuação → Blocked | A-fonte; ×lambda |
| W/navigation.rs:561–562 | **1.0 L/T** | Critério de chegada `body.vel.abs()<1.0` | A-fonte; ×lambda; distinto de v_giro_max apesar de mesmo valor |
| W/scenario.rs:117–119 | 1.0 L/T | Default RON de `v_giro_max` | A-fonte default; ×lambda |
| W/navigation.rs:1279–1290 | max(1.0 L), 16/32*machine epsilon*scale | Busca e deduplicação de nós de anexação por s | D+A; escalar piso L, manter fatores ULP adimensionais |
| W/navigation.rs:1227,1294–1298,1368–1399,1476–1546 | EPS (1e-9 L) | Visibilidade de arco, posição dos nós, wrap de Follow, escolha e liberação de vértices e projeção de path | A-fonte; ×lambda; mesmos usos de EPS discriminados acima |
| W/navigation.rs:485–510 | 0.5*nav_ld_min=20 L, vertex_tol=8 L | Reancorar circuito; tolerância transversal de continuação | D; equivariantes se inputs escala; inset também precisa escalar |
| W/navigation.rs:590 | `capture+2*EPS` | Busca ligeiramente anterior ao vértice para igualdade/liberação | D+A; 2 N, ambas distâncias ×lambda |
| W/navigation.rs:671–678,716–718 | `physical_distance/dt`, `max(d_phys-|v|dt,0)` ou `max(d_arc-vertex_tol,0)`, `a_brake=.8*max_accel` | Limites de aproximação/frenagem/chegada | D; homogêneos se todas entradas/tolerâncias escala; .8 adimensional |
| W/navigation.rs:736–776,1160–1164 | `Ld=max(target_s-projection.s,EPS)`; `kappa=2*sin(alpha)/Ld`; limite `yaw_limit/abs(kappa)` | Pure Pursuit | D+A; Ld×lambda, kappa÷lambda, v_limit×lambda; EPS misturado deve separar |
| W/scenario.rs:69–71 | 10 L | `default_margin_extra` | A-fonte default; ×lambda |
| W/scenario.rs:297–299 | 10 L | `default_cross_track_limit` | F/A-fonte; ×lambda |
| W/world.rs:7,310,320,411,430–455,544 | `GEOM_EPS=1e-9` L | Comprimento degenerado, projeção, ponto sobre aresta, tie, intervalo visível mínimo; quadrado na checagem de length_sq | A-fonte; ×lambda; `GEOM_EPS²` então ×lambda² |
| W/world.rs:315,538 | mesmo GEOM_EPS=1e-9 N | Limites de parâmetro t e `subtract_interval` em t, descarte de resíduos normalizados | N; NÃO escalar esse uso |
| W/world.rs:13–14 | `max(...,1.0 L)`, 16*machine epsilon*scale | Visibilidade em s | D+A; piso ×lambda, multiplicador adimensional |
| W/geometry.rs:94,118,127,130 | 1e-12 L | Distinguir segmento axial/paralelo, recorte e oclusão | A-fonte; ×lambda; fixo muda classificação extrema |
| W/geometry.rs:152–155 | piso 1 L em coordinate_scale; max(128*epsilon*scale,1e-9 L) | Guarda espacial conservadora ao recortar janela | D+A; ambos pisos ×lambda; 128 N |
| W/geometry.rs:154 | `max(spatial_guard/segment_length,32*epsilon)` | Margem de parâmetro t | D/N; equiv. se guarda e comprimento escala |
| W/graph.rs:9,163,453 | `EPS=1e-8` L | Aresta na costura de comprimento > EPS; deduplicação de pontos de interseção | A-fonte; ×lambda |
| W/graph.rs:242 | 1e-12 L | Relaxamento de A* (também Dijkstra): `tentative+eps<g_score` | A-fonte; ×lambda; pode alterar desempate/rota |
| W/graph.rs:291–316 | `max(...,1.0 L)`, 32/16*epsilon*scale | Dedupe de s e ponto/nó e tolerância de arco visível | D+A; piso ×lambda; fatores N |
| W/graph.rs:392–399 | `max(...,1.0 L)`, `256*epsilon*scale`, `2*max(128*epsilon*scale,1e-9 L)` | Reconhecer borda de oclusor e ancorar s na extremidade visível recuada | D+A; pisos ×lambda; manter margem conservadora, não confundir as duas tolerâncias |
| W/graph.rs:434,437 | `EPS=1e-8` L² | Paralelismo/colinearidade (cross), rejeição de segmentos degenerados (`dot(r,r)`) | A-fonte; ×lambda², não L |
| W/graph.rs:444,462 | mesmo EPS N | Comparação de parâmetros t/u em interseção | N; não escalar |
| W/world.rs:179,364,385 | `ceil(R_max)+margin_extra` e reconstrução do extra subtraindo ceil | Zona segura; retângulo da tela e recorte dos trilhos | D+A/quantização; **não homogêneo mesmo escalando todos os RON** |
| W/world.rs:476–479 | `R_max=max(norm(hip_local)+l1+l2)` | Raio máximo dos pés em torno do corpo | D; equiv. exatamente em aritmética real |
| W/world.rs:510–544 | comprimentos de segmento, acumulados e intervalos de arco | Coordenadas do trilho, visibilidade e comprimento | D; ×lambda, sujeito às guardas e ceil acima |

### 4.1 Espaçamento dos nós, margem e derivados concretos

Não há uma constante de espaçamento entre nós. `NavigationGraph::build` (`W/graph.rs:73–175`) cria candidatos nos extremos de intervalos visíveis, vértices no interior desses intervalos e cruzamentos entre trilhos. Junta posições equivalentes a erro de arredondamento; conecta arcos consecutivos visíveis. `plan_goal` (`W/navigation.rs:1167–1250`) insere origem e objetivo em grafo temporário. Custos são `s1-s0`, comprimento de arco na costura e distâncias entre projeções na mesma aresta. A* usa distância euclidiana como heurística. Todos são D (×lambda), salvo alteração de topologia pelas tolerâncias e quantização. Não confundir grade de desenho de 50 px (`R/walk.rs:606/609`) com grafo de navegação.

`R_max` da generic ≈269.31767 L (`hypot(90,42)+90+80`); margem atual 280 L (`ceil(R_max)=270` + `margin_extra=10`). Com lambda=2, margem teoricamente equivalente=560 L; implementação com R_max escalado e extra=20 dá ceil(538.635...) +20 =559 L. O erro de um pixel é suficiente para mudar trilhos, nós e trajetória. O arredondamento deve ocorrer no referencial de apresentação ou com quantum explicitamente escalado se preservar a semântica da baseline for requisito. A escolha futura não foi aplicada.

Outros derivados: `l1+l2=170 L`, `abs(l1-l2)=10 L`, raio de home extremo `hypot(190,145)` (~239.008 L), alvo de pé em 45 L/T e 0.18 s prevê 8.1 L, lookahead nominal em 45 L/T=67.5 L, máximo deslocamento próprio por tick=45/60=.75 L, máximo do pé por tick=900/60=15 L, máxima variação de velocidade por tick=180/60=3 L/T, `a_brake=144 L/T²`, máximo transporte por tick `1500/60=25 L`. Todos são D (×lambda); `min_dwell_ticks=60`, `dt=1/60`, `CORNER_ALIGNMENT=5°`, e frações não escalam.

## 5. Cenários, gates e fuzz em `src` — absolutos de validação

| Arquivo:linha | Valor | Unidade | Uso / escala |
|---|---:|---|---|---|
| W/scenario.rs:709 | 1e-12 | L | Considera frame_delta para contar tick ativo | F/A-fonte; ×lambda |
| W/scenario.rs:944 | 6 | L | Rejeita folga mínima global no cenário | F/A-fonte; ×lambda (mesmo limite físico do core) |
| W/scenario.rs:950 | 1e-8 | L | Tolerância de frame_delta acumulado | F/A-fonte; ×lambda |
| W/scenario.rs:1195 | 1e-8 | L | Seleção da primeira aresta válida para heading inicial do fuzz | F/A-fonte; ×lambda |
| W/scenario.rs:1210 | screen (0,0)–(4000,3000) | L | Dimensões do mundo aleatório | F; ×lambda |
| W/scenario.rs:1221–1224 | x=320..3400; y=320..2300; w/h=120..420; limites 3950-x / 2950-y | L | Posição/dimensão das janelas aleatórias | F; ×lambda em todos os limites para reproduzir mesma cena com mesma seed |
| W/scenario.rs:1235–1236 | rail_offset=0, margin_extra=10 | L | Mundo do fuzz | F; zero fixo, 10×lambda |
| W/scenario.rs:1249,1269 | 2.5*nav_ld_min (100); min(2*nav_ld_min,0.45*interval_len) | L | Comprimento mínimo de trecho e separação de metas | D; equiv. se config escala |
| W/scenario.rs:1268 | 1e-9 | L | Permissão de wrap do trilho | F/A-fonte; ×lambda |
| W/scenario.rs:1301 | 1e-8 | L | Projeção coincidente ao selecionar objetivo | F/A-fonte; ×lambda |
| W/scenario.rs:1364 | 1e-8 | L | Comparar custo A* e Dijkstra | F/A-fonte; ×lambda |
| W/scenario.rs:1383 | 0.05 | L/T | Corpo parado o suficiente para emitir nova meta no fuzz | F/A-fonte; ×lambda; **não** é a captura de 0.05 L |
| W/scenario.rs:1429 | 10 | L | Limite transversal do fuzz | F/A-fonte; ×lambda |
| tools/check_motor_probe.py (`check_rows`, `check_world`) | 8 | L | Margem experimental de aprovação do motor e mundo | F/A-fonte fora de src; ×lambda ou medir em unidades normalizadas |
| tools/turn_probe_report.py, tools/yaw_certification.py | 8 (margem), 6 (física nos relatórios) | L | Gates de varreduras | F; transformar juntamente com dados medidos |

Eficiência 0.8, tolerância 1e-9 em eficiência (`scenario.rs:926,939`) são N. As frações 0.45/0.05/0.1/0.8 do sorteio de metas são N. As grades experimentais de velocidade 0/15/25/35/45 px/s (nos exemplos e ferramentas) são inputs de ensaio, escalar antes de comparar e manter os rates angulares. Hashes FNV usam bits dos floats de posição/velocidade: **hash bruto nunca é o critério de equivariância**; preservar golden na escala 1 e comparar trajetórias normalizadas nas outras escalas.

## 6. Todos os RON de layout/cenário — valores dimensionais agrupados

Aqui os valores são entradas absolutas de fixture (F/A-config). Para um ensaio globalmente escalado, cada coordenada, distância, tolerância, deslocamento por tick, velocidade e aceleração é multiplicada por lambda. Tempo, heading, z, dir, ticks, ângulos, contagem de iterações e flags permanecem fixos. Não confundir esses valores com limites globais da espécie.

### 6.1 Layouts e cenários de mundo

Todos os 4 `layouts/world/*.ron` e 15 `scenarios/world/*.ron` têm tela `(0,0)–(2400,1800)`, `rail_offset=0`, `margin_extra=10`. Abaixo, retângulos são `(xmin,ymin)–(xmax,ymax)`. Definições compactas de retângulos repetidos (não são novas constantes no código):

| Alias | Retângulo (L) |
|---|---|
| M | (900,700)–(1500,1100) |
| T-left | (600,600)–(1200,1000) |
| T-right | (1200,800)–(1600,1200) |
| Low | (700,700)–(1600,1100) |
| High | (1100,650)–(1350,950) |
| Mobile | (800,700)–(1400,1100) |
| Carried | (700,700)–(1300,1100) |
| Occluder | (1050,650)–(1450,950) |
| Full | (0,0)–(2400,1800) |
| Z1 | (800,700)–(1200,1000) |
| Z2 | (1300,700)–(1700,1000) |

| Layout (`layouts/world/…ron`) | Janelas |
|---|---|
| empty | nenhuma |
| multi_window_t | T-left, T-right |
| overlap_occlusion | Low, High |
| single_window | M |

| Cenário (`scenarios/world/…ron`) | Janelas | Start (L) | command.s (L) | cross_track_limit (L) | Ações e frame_delta esperado (L) |
|---|---|---|---:|---:|---|
| carried_then_occluded | Carried, Occluder | (850,700) | 0 (Follow) | 10 | dx=2.5, dy=0, ticks 0–179 (150 L/T) |
| maximized_window | Full | (1200,280) | 0 (Follow) | 10 | nenhuma |
| occluded_span | Low, High | (850,700) | 0 (Follow) | 10 | nenhuma |
| rail_corner_hard | M | (1400,700) | 900 | 10 | nenhuma |
| rail_corner_smooth | M | (1000,700) | 450 | 15 | nenhuma |
| rail_loop_window | M | (1200,700) | 0 (Follow) | 10 | nenhuma |
| rail_straight | M | (1000,700) | 520 | 10 | nenhuma |
| rail_switch_T | T-left,T-right | (1200,900) | 1400 | 10 | nenhuma |
| screen_border_loop | nenhuma | (1200,280) | 0 (Follow) | 10 | nenhuma |
| switch_carried | T-left,T-right | (1200,700) | 1400 | 10 | dx=0, dy=1.666666666667 ticks 0–59 (100 L/T); mínimo 73.333333333 L, 44 ticks aplicados esperados |
| window_close | Mobile | (900,700) | 0 (Follow) | 10 | Close tick180, sem delta dimensional |
| window_drag | Mobile | (900,700) | 0 (Follow) | 10 | dx=1.666666666667,dy=0 ticks 0–179; mínimo 300 L |
| window_fast_move | Mobile | (900,700) | 0 (Follow) | 10 | dx=30,dy=0 tick30 (1800 L/T, acima de max_frame_speed) |
| window_resize | Mobile | (900,700) | 0 (Follow) | 10 | novo rect (800,700)–(1450,1100), tick60 |
| z_tie_rejected | Z1,Z2 | (1000,700) | 0 (Follow) | 10 | nenhuma; empate z de propósito |

Zeros dimensionais permanecem zero sob escala. Campos `expected_frame_delta_min` ausentes default zero, `dx/dy` ausentes zero. Os testes espelhados são gerados por `mirror_scenario` (axis_sum=screen.min.x+screen.max.x, D homogêneo), não RON adicionais. `s=0` em Follow está presente na fixture mas não define um alvo Goal. Start y=280 nos casos da tela depende da margem atual, portanto deve acompanhar a política de margem escolhida, não permanecer absoluto.

### 6.2 Marcha — `scenarios/walk/*.ron`

Todos usam `body.pos=(0,0)`, `max_accel=180 L/T²`, `max_omega=1.2 rad/T`, `dt=1/60`, `species/generic.ron`. Entradas dimensionais adicionais:

| Arquivo | `commands[].v` (L/T) | Uso |
|---|---|---|
| accelerate_stop | 55,0 | aceleração e parada |
| circle | 35 | giro contínuo em movimento; raio derivado 437.5 L a omega .08 |
| spin | 0 | giro estacionário |
| straight | 45 | caminhada reta |
| zigzag | 30 em todos os seis spans | mudança de sinal angular |

Todos F/A-config, velocidades/aceleração ×lambda, tempos/omega invariantes. Estes cenários legados não passam pelo controlador motor de navegação; 55 L/T da fixture accelerate_stop não é uma autorização de cruise de navegação acima de 45 L/T.

### 6.3 IK — `scenarios/ik/*.ron`

Raiz omitida = (0,0). Valores dimensionais completos por cenário agrupado; todos F/A-config, ×lambda. `orbit=16` nos dois orbit é contagem, não comprimento.

| Arquivo | target (L) | l1,l2 (L) | surfaces (L) |
|---|---|---|---|
| bend_left, bend_right | (120,50) | 100,100 | — |
| beyond | (260,150) | 100,100 | — |
| inside_min | (40,30) | 150,60 | — |
| max_reach | (200,0) | 100,100 | — |
| near | (60,40) | 100,100 | (-160,110)–(260,110) |
| on_root | (0,0) | 100,100 | — |
| orbit_left, orbit_right | (150,0) | 100,100 | — |
| short_l2 | (100,40) | 120,15 | — |
| unequal | (110,-60) | 140,70 | (-160,110)–(260,110) |

### 6.4 FABRIK — `scenarios/fabrik/*.ron`

Raiz omitida=(0,0). Todos F/A-config, ×lambda em target, lengths e tolerance. Ângulos absolutos e max_iters não escalam.

| Arquivo | target (L) | lengths (L) | tolerance (L) |
|---|---|---|---:|
| beyond | (300,-200) | 80,60,40 | .001 |
| four_curl | (30,-90) | 60,50,40,30 | .001 |
| long_chain | (110,-70) | 30 repetido 8 vezes | .001 |
| near_root | (15,10) | 60,60,60 | .01 |
| near_straight | (60,60) | 60,50,40 | .001 |
| three_bone | (-50,90) | 80,60,40 | .001 |
| two_bone | (80,120) | 100,100 | .001 |

## 7. Renderização: separar unidades de mundo de pixels do SVG

A maior parte das medidas de desenho abaixo é **V** e não pode alterar pose, trilhos ou decisões. Não há motivo para escalar fonte/padding de UI quando a intenção é manter legibilidade. Quando a medida está no espaço de mundo e define uma forma física desenhada (ex.: corpo), precisa acompanhar a escala da geometria para manter semelhança visual. Os valores de estilo são agrupados por função; não são contratos físicos.

| Arquivo / função | Valores absolutos/derivados | Uso / efeito |
|---|---|---|
| R/walk.rs:448–535 `render_gait_timeline` | width 1480, left 178, top 78, row_h 29, chart_w 1232, rodapé 70; offsets 18,2,4,22,12; largura mínima 1 e sobreposição .8 | V; pixels do gráfico, não locomotor |
| R/walk.rs:578–670 `render_trail` | padding mundo 90, grid 50, canvas 1200×1000; offsets rótulos 2,5,4,3,18; seta heading 40; raios 5, traço 1/1.5/2, dash 8/5 | V; grid de desenho, não espaçamento de nós; 90,50,40 são absolutos no desenho de mundo, quebram semelhança visual se fixos |
| R/walk.rs:697–824 `render_frame_strip` | padding mundo 14, side floor 1; cell 280, gap12, height390, y42; seta mundo42, hip r4, joint r3.5, foot r=4+.12*swing_height, destaque=.42*view_size, strokes 1.2/1.6/2 e dash5/4; offsets4,18,34 | V; parte mundo mistura raio absoluto com altura escalada |
| R/walk.rs:834–889 `render_walk_contact_sheet`/bounds | width1800, row_height408, cabeçalho58; fallback -100..100, mínimo extensão1, ajuste ±.5 | V; bounds absolutos afetam câmera somente |
| R/sheet.rs:6–9,33–47 | CELL240, PAD8, CAP_LINE15, 3 linhas; borda -1/+2, legenda14 | V; contact sheet |
| R/svg.rs:45–89 | piso de grade1e-9 L, step quantizado por 1/2/5/10×potência de dez; fallback lado100 L, mínimo lado1 L, margem proporcional1.24 | V; não preserva grade idêntica para lambda arbitrário, sem influência física |
| R/svg.rs:125–324 | fonte, traços, anéis, raio de marcadores, setas e dashes derivados de side (0.026, .002, .008, .02, .012, .003, .006, .014, .004, .03, .007 etc.) | V/D; proporções N; acompanham side se side escala; limites anteriores afetam side |
| R/svg.rs:353–368 | canvas640, line_h22, gap12 | V; tela do relatório |
| R/main.rs:35; W/main.rs:26,330; W/scenario.rs:1010–1011 | raster scale1.5/1.0 (N), contact sheet1600, nav plots1200×720, strip1200 | V; dimensões de saída |
| W/render.rs:39–97 `render_world_map` | mapa usa width/height de screen (D); labels 8/20,8/-8,±3,6/-7; fontes15/13/10/11; raios5; strokes2/3, dashes9/5,6/5; R_max derivado | V; estilo fixo em coordenadas de mundo |
| W/render.rs:105–140 `render_path_overlay` | path width5, Ld ring derivado, stroke2 dash5/4, raios6/4/10, vertex labels ±12, fonte11/stroke3 | V; anotação de vértice 20° angular independente |
| W/render.rs:145–240 `render_nav_plots` | padding60, top22, offsets18/14/24/55/20/85/18/35/48/120/150/33/3, fontes14, strokes2.5; pisos numéricos1e-9 em séries | V; pisos têm unidade da série (L, L/T, ângulo/T ou curvatura conforme dado) |
| W/render.rs:251–340 `render_route_strip` | height430; mapa x20,y18,w=width-40,h205; marcadores r8/3.5, seta mundo24; card gap10,x20,y270,centro y+72, escala de card `(w-20)/540` e `88/540`; corpo **110/50** e seta28 fixos multiplicados por card_scale; traços1.2/1.5/1.8/2.2/2.5, raios2.5/2.8, legenda132 | V; corpo de card usa dimensões absolutas da generic, não `BodyContour`; 540 é referência de mundo hardcoded. **Bug visual de escala/espécie** potencial, não altera física |
| W/render.rs:351–401 `render_contact_sheet` | w-60, card_h365, base80,row gap12, x20,y78, raio10, texto12/22, pad10,gap8,map158,nav104,strip104,top34,footer8 e fontes15/10 | V; dimensões de relatório |
| W/render.rs:460–487 `render_rail`/arc | 1e-6 L (lacuna ocluída desenhável), 1e-9 L (vértices internos do arco); strokes3, dash7/6 | V/A-fonte; alteram a visualização de trechos minúsculos, não visibilidade física |

A precisão decimal dos SVG/CSV é também uma quantização de apresentação; não usar coordenadas arredondadas do SVG para reconstituir estado de simulação. A visualização deve aceitar pixels de tela separados de unidades de mundo.

## 8. Diagnóstico e proposta (nenhuma alteração ainda)

### 8.1 O que já é homogêneo

- `Body::update`: limite de aceleração e integração discreta, sem arredondamento espacial interno; escala x, v, a e dt fixo.
- FK/lei dos cossenos, FABRIK e alvos de swing: relações ideais homogêneas se comprimentos, tolerâncias e `gait.k` escala. Degenerações/tolerâncias absolutas são os obstáculos.
- Pure Pursuit: lookahead L/T*T→L, curvatura 1/L, yaw = v*kappa; a frenagem `sqrt(2*a*d)` escala linearmente. Tabela de movimento precisa de bins de velocidade escalados, omega permanece fixo.
- Custos do grafo e transporte de referenciais, enquanto a topologia e a classificação de visibilidade forem idênticas. `frame_delta/dt` escala se delta escala e max_frame_speed escala.

### 8.2 Bloqueadores concretos mesmo escalando todas as entradas RON

1. Folga física 6 L e margem de certificação 8 L são fixas fora dos RON. Ex.: a folga medida de 9.151431 L na baseline se torna .9151431 L com lambda=.1; geometria semelhante reprovaria o 6 L fixo. Mesmo problema nas emergências/limiares se a espécie não for transformada integralmente.
2. `MotorConfig::validate` rejeita tolerância home escalada acima de 1e-9 L. Escalar a configuração para lambda=2 dá 2e-9 L (deveria ser equivalente), mas falha no teto do fonte.
3. `ceil(R_max)` não é homogêneo; margem, trilho screen e oclusões mudam. A quantização em px deve ter semântica clara.
4. `INVARIANT_TOL`, `GEOM_EPS`, `EPS`, `STOP_EPS` têm usos de unidades distintas. Um ajuste global de um número não pode preservar L, L², 1/L e N simultaneamente. Não afrouxar verificações ou fundir invariantes.
5. Defaults, 1 px/s de chegada, 2 px de inset, 0.05 px de captura, 1e-8 px/s de stop, bins angulares por velocidade, `gait.k`, arredondamentos e tolerâncias de grafo: alteram decisões e ticks, não apenas a aparência.
6. Fuzz, RON, gates e valores esperados precisam ser normalizados no ensaio; não atualizar golden de escala 1. Formatação de coordenadas e hashes brutos não são métricas de equivariância.

### 8.3 Caminhos arquiteturais possíveis (decisão pendente)

**Recomendação:** primeiro separar unidade canônica da simulação e transformação mundo/desktop. Manter a espécie generic congelada como referência `scale=1`. Em coordenadas canônicas, converter inputs do mundo por 1/lambda, velocidades por 1/lambda e aceleração por 1/lambda, emitir pose em px por lambda. As constantes físicas continuam na unidade canônica de referência; evita multiplicar vários eps de dimensões diferentes sem pensar. Ainda requer decidir semântica do arredondamento de margem e escrever testes em escala. Se simular diversas espécies/escala dentro de um mesmo mundo físico em vez de uma transformação global, definir um comprimento de referência anatômico por espécie; cada parâmetro relativo deve derivar desse comprimento, e as tolerâncias de geometria devem ter dimensões explícitas. Uma escala só de câmera não atende ao requisito de aranha menor fisicamente no desktop.

Não há necessidade de escolher novos valores físicos sem medir. Para preservar baseline, usar razões da baseline por um comprimento de referência quando fizer sentido (ex.: corpo de 220 L ou alcance de referência de 170 L); ainda não escolhemos esse comprimento. A folga 6 L e gate 8 L têm papéis distintos de goal_tol=6, vertex_tol=8, emergency_margin=8 e não devem virar uma única constante compartilhada.

**Gate proposto:** comparar lambda=1 com .1,.25,.5,2 e valores não inteiros; mesmo seed, dt, heading, omega, comandos escalados, mundo e objetivos escalados. Normalizar de volta posições, velocidades, comprimento de arco/custo, distâncias, folgas; comparar sequência de fases/estados/grupos, ticks de transição, suporte/soltura, chegada, eficiência, A* vs Dijkstra, visibilidade e critérios de segurança, com erro numérico documentado. Testar separadamente escalas no mesmo desktop sem escalar ambiente. Executar grade de giros e transições no envelope normalizado e regressão original. Não exigir identidade bit a bit para floats transformados nem alterar os hashes golden em lambda=1. A prova de segurança continua amostral.

## 9. Limitação e verificação adicional de ocorrências

A árvore e todos os RON foram lidos por GitHub, e os valores operacionais foram auditados por função. Não houve checkout integral executável neste ambiente. Não afirmo que a tabela contém cada literal de teste e cada atributo SVG individualmente: eles são entradas de teste/apresentação e estão agrupados ou fora da classificação semântica exaustiva. Para produzir um índice mecânico de todas as linhas numéricas, inclusive os casos de teste embutidos, sem escrever no repositório, no clone local pode-se executar:

```bash
git rev-parse HEAD
git grep -nE '[0-9]+([.][0-9]+|[eE][-+]?[0-9]+)' -- 'crates/*/src/*.rs' 'crates/*/src/**/*.rs' '*.ron'
```

Esse índice inclui números adimensionais, ângulos, clocks, cores/strings e constantes de teste; exige interpretação por unidade. Não é um substituto da auditoria semântica acima. Nenhuma certificação de escala foi executada e nenhum arquivo de implementação foi modificado.
