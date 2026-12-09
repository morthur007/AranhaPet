# Log de decisões

| # | Decisão | Motivo |
|---|---------|--------|
| 1 | Toolchain fixa em Rust 1.100.1 | Versão com que o estágio foi validado (as dependências atuais exigem edition 2024, indisponível no 1.75). Subir a versão é uma decisão explícita. |
| 2 | `two_bone_ik` e `fabrik` retornam `Result<_, IkError>` | A spec aceita "erro ou estado definido" para comprimento zero; erro evita um estado enganoso. Entradas válidas nunca retornam erro. |
| 3 | `eps = 1e-9` no clamp do alcance | Evita `d = 0` e `acos` fora do domínio; `reached` usa o mesmo intervalo, então `reached ⇒ foot = target` exato. |
| 4 | Alvo na raiz usa direção `(1,0)` | Direção indefinida; convenção determinística e documentada. |
| 5 | Se `|l1−l2|+eps > l1+l2−eps` (l2 minúsculo), o intervalo colapsa para `max(l1,l2)` | Evita intervalo invertido; sem pânico. |
| 6 | `Pcg32::range(a,b)` devolve `a` quando `a ≥ b` ou quando o arredondamento atingiria `b` | Garante `[a,b)` sem pânico. |
| 7 | SVG com 2 casas decimais | Snapshots estáveis entre plataformas (libm pode diferir no último bit). |
| 8 | Snapshots golden em `snapshots/` na raiz (via `insta` `snapshot_path`) | Segue a estrutura da spec. |
| 9 | Feature `png` (resvg) ligada por padrão em `spider-render` | O comando da spec funciona como escrito; testes de snapshot não dependem dela. |
| 10 | CLI sem `clap` (parse manual) | Evita dependência nova. |
| 11 | Dependências além da spec: `serde` e `ron` (cenários em RON), `resvg` (PNG, opcional) | RON é exigido pela spec; serde é requisito do `ron`. |
| 12 | Limitação conhecida do FABRIK: cadeia **exatamente colinear** com alvo **no mesmo eixo** dentro do alcance não converge | As passadas só deslizam ao longo da reta e o pé volta ao comprimento total. Coberto por teste (`collinear_chain_with_target_on_its_axis_is_stuck`); os cenários evitam o caso. Não corrigido, pois exigiria matemática fora da SPEC. |
| 13 | FABRIK converge linearmente: a 1e-9 alguns casos aleatórios precisam de milhares de iterações (achado do proptest: 5060 iterações) | O orçamento de iterações dos testes de propriedade é 50.000; **a tolerância 1e-9 não foi alterada**. Em jogo, usar tolerância ~1e-3 px e poucas iterações por quadro. O caso achado está salvo em `proptest-regressions/`. |
| 14 | `#[allow(clippy::should_implement_trait)]` em `Vec2::add`/`sub` | A spec exige esses nomes de método; os operadores `+`/`-` delegam para eles. |
| 15 | `normalized_or_zero` divide cada componente por `len` (e não multiplica por `1/len`) | `1/len` estoura para infinito com vetores subnormais (bug achado pelo teste). |
| 16 | Teste `proptest` com `with_cases(10_000)` fixo no código | A Definition of Done exige 10.000 casos; a variável `PROPTEST_CASES` não os reduz acidentalmente. |
| 17 | `reached=false` em `max_reach` (alvo exatamente em `l1+l2`) | O intervalo de alcance tem `eps`; o pé encosta no alvo (erro < 1e-9) mas a flag segue o clamp. |
| 18 | Corpo usa monociclo com aceleração linear limitada e `omega` limitado diretamente; a posição integra com o heading do início do tick | Mantém a ordem da equação do estágio 2 explícita e determinística. |
| 19 | Estados `Stance`/`Swing` ficam por pata; o pé em stance não é reescrito pelo IK | IK desenha a cadeia, mas a âncora imutável controla a locomoção. |
| 20 | Um grupo inteiro inicia swing somente quando todas as patas fora dele estão em stance | Garante no mínimo quatro apoios na marcha tetrápode e impede sobreposição dos grupos. |
| 21 | `group` é a única fase configurada por pata; a ordem inicial segue `gait.groups` e a defasagem é medida após a execução | `phase_offset` ficava em `LegConfig` (`leg.rs`) e era lido por `Simulation::new()` (`gait.rs`) para montar a ordem inicial de grupos; era metadado, não fase observada. Não aplicar fase ao agendamento sem aprovação explícita. |
| 22 | Swing 2D usa smoothstep e altura apenas visual; duração respeita o limite de velocidade pela derivada máxima 1,5 | Impede teleporte e mantém a trajetória suave sem inserir eixo vertical na cinemática. |
| 23 | Passo e alvo final são validados separadamente contra o alcance; configuração impossível retorna erro | Evita mascarar um passo inválido por clamp geométrico inconsistente. |
| 24 | FNV-1a determinístico sobre ticks, corpo e pés ordenados | Permite comparar execuções sem adicionar dependência de hashing. |
| 25 | Relatórios do estágio 2 são SVG vetorial e PNG opcional; animação GIF/APNG fica opcional e não é necessária para o DoD | Mantém o núcleo sem dependências de mídia e os relatórios reproduzíveis. |
| 26 | Os cenários curvos usam yaw mais suave que o limite máximo do controlador | A geometria de oito patas precisa permanecer separada em curvas; os testes registram violações em vez de afrouxar a invariante. |
| 27 | Quadris dianteiros em `x=+90` e traseiros em `x=-90`; `x=-135` era assimétrico e é rejeitado | A geometria simétrica atende ao contorno 220×100 px e ao alcance de `home` de 70–85%. Na geometria anterior com ossos 85/85, o giro tinha folga mínima de 6,0069 px; essa medida foi superada pela geometria B registrada na decisão 35. |
| 28 | A ponta do IK deve coincidir com a âncora real do pé em todas as poses | `reached=false` é válido no visualizador geral do estágio 1, mas não pode ser aceito como pata apoiada no estágio 2. A marcha agora reporta `ik_anchor_mismatch`. |
| 29 | O corpo usa envelope retangular de 220×100 px; `home` ocupa 70–85% do alcance total | Os quadris precisam caber no casco e os apoios domésticos devem permanecer em uma faixa de alcance comparável entre as oito patas. Configuração genérica: `home` externo 84,5%, interno 71,6%. |
| 30 | Folga mínima de 6 px é aplicada entre cada segmento de patas vizinhas | Ausência de interseção não garante espaço físico; a distância mínima de segmento é verificada em todos os ticks. |
| 31 | A fase do diagrama é medida pelos ticks de início de swing; não se aplica ao scheduler | O critério medido A/B deve ficar entre 0,35 e 0,65. A ordem continua vindo de `gait.groups` até aprovação explícita de fase no agendamento. |
| 32 | A tira de quadros usa `viewBox` quadrado adaptativo por postura e inclui quadris, joelhos, pés e contorno | Elimina o corte L4/R4 sem aumentar indiscriminadamente a escala de todos os quadros. |
| 33 | `bend` é uniforme por lado: todas as patas L usam `Left` e todas as R usam `Right` | Preserva a orientação externa dos joelhos em toda a fileira; o teste valida uniformidade intra-lado e oposição entre lados. |
| 34 | `foot_lookahead=0.18 s` mantido como limitação conhecida da espécie `generic` | A fase medida passa nos cinco cenários. A 45 px/s o atraso médio em stance é cerca de +9,89 px: excede a meta de calibração proposta de ±4,5 px, mas permanece abaixo de `step_threshold=18 px`; a banda ±4,5 px não é invariante rígida. Não alterar fórmula nem scheduler neste fechamento. Uma regra de separação mínima entre inícios dos grupos fica registrada para polimento futuro, sujeito a teste e revisão próprios. |
| 35 | Geometria B aplicada à espécie genérica: `l1=90 px`, `l2=80 px` | O alcance máximo permanece 170 px e `R_max` não muda; o alcance mínimo geométrico passa a 10 px (+ `EPS` do IK). O teste `option_b_links_90_80_have_ten_pixel_minimum_reach` cobre alvo na raiz, abaixo do mínimo e dentro do intervalo. A referência Python mediu 9,701242 px no `spin` (tick 165, L3/L4, hip-knee/hip-knee) e pelo menos 10,417165 px nos demais cenários. Limite rígido de 6 px preservado. A confirmação final depende da suíte Rust após esta alteração. |

| 36 | Relatórios do renderizador Rust incluem fase medida e folga mínima real | Cada `*_report.txt` calcula a fase A/B dos ticks reais de swing e procura a menor distância entre os quatro pares de segmentos das patas vizinhas, percorrendo todos os frames. A identificação inclui tick, par e segmentos. Os valores do harness Python permanecem explicitamente rotulados como referência independente. |
| 37 | `PROPTEST_CASES=10000` é impresso e executado explicitamente pelo script de validação | O log registra a linha literal `PROPTEST_CASES=10000 cargo test --workspace --locked`. Propriedades gerais respeitam essa variável; as duas propriedades IK do núcleo fixam 10.000 casos. A convergência do Pure Pursuit e a equivariância de `apply_frame_delta` respeitam `PROPTEST_CASES=10000`, assim como as demais propriedades; ambas executam várias iterações de simulação por caso. |

## Estágio 3 — decisões de mundo e navegação

| # | Decisão | Motivo |
|---|---|---|
| 38 | O mundo usa tela 2D sem gravidade e retângulos axis-aligned | Preserva o modelo aprovado e permite recorte exato de bordas por intervalos 1D. |
| 39 | Trilhos têm `rail_offset=0` por padrão; o corpo fica centrado sobre a borda | As patas operam dos dois lados da superfície sem adicionar uma transformação não especificada. |
| 40 | Valores `z` de janelas são únicos; empate é `WorldError::DuplicateZ` | Evita desempate silencioso da oclusão. |
| 41 | `R_max` é `max(|hip|+l1+l2)` a partir do centro do corpo; margem segura é `ceil(R_max)+folga` | O valor anterior de 145 px não cobria a extensão máxima das pernas. Para `generic`, `R_max≈269.3` e margem inicial 280 px. |
| 42 | Trilhos de janela são recortados à zona segura e subtraídos por retângulos de z superior | Somente bordas seguras e visíveis podem entrar no grafo. A tela maximizada não produz trilho de janela útil. |
| 43 | Grafo conecta apenas nós adjacentes ao longo de um arco visível | Impede diagonais que cortam vértices ou atravessam regiões ocluídas. |
| 44 | A* é o planejador; Dijkstra permanece apenas como oráculo | Heurística euclidiana é admissível para custo de comprimento. |
| 45 | Seguimento é Pure Pursuit clássico `kappa=2*sin(alpha)/Ld`, com `omega=clamp(v_des*kappa)` | Mantém a definição formal solicitada e usa velocidade comandada para evitar travamento na partida. |
| 46 | Vértice duro (>20°) freia, para a até 8 px, gira no lugar e só segue com erro <5° | Não corta quina; giro geral mantém histerese 60°/20°. |
| 47 | `apply_frame_delta` é a única extensão permitida do núcleo Stage 2 | O transporte de uma janela móvel precisa transladar todo estado mundial; não altera o scheduler ou as fórmulas da marcha. |
| 48 | Carregamento exige estado `Following`, suporte `Surface(id)`, proximidade <=25 px e velocidade da janela <=1500 px/s | Evita carregar durante giro, resize, fechamento ou movimento excessivo. |
| 49 | Oclusão da superfície de apoio solta a aranha sem alterar coordenadas mundiais | A superfície não pode transportar o corpo por um trecho não caminhável. |
| 50 | A troca de superfície só ocorre em nó/interseção compartilhada dentro de 25 px | A continuidade mundial é exata; não há salto entre referenciais. |
| 51 | Curva física suave de 15° não é representável por retângulos axis-aligned | A classificação angular é testada em caminho sintético; uma cena física rotacionada exigiria estender o modelo de superfície explicitamente. |
| 52 | O fuzz Stage 3 gera um mundo aleatório de 1–6 janelas por seed, mantém `Simulation` por 10.000 ticks, escolhe objetivos aleatórios no trecho visível e renova o objetivo ao chegar/parar; A* é comparado com Dijkstra em cada tick | Evita substituir rota e mundo a 60 Hz (o que simularia teleporte do cenário, não navegação). Mudanças de janela, arraste, resize, fechamento e oclusão são exercitadas nos cenários determinísticos. Cada seed é executada duas vezes para verificar o hash. |

| 53 | A invariante de stance compara somente ticks em que o pé esteve em stance e permaneceu em stance | A passagem stance→swing encerra o apoio e permite que o pé comece a mover; a passagem swing→stance inicia uma nova âncora. Durante stance→stance, somente `frame_delta` é permitido e a tolerância permanece estritamente `<1e-9`. Implementado no módulo Stage 3 `spider-world::invariants`, sem tocar `spider-core::invariants`. |
| 54 | A validade do caminho é verificada também no fuzz integrado | Todas as arestas após o conector inicial de reentrada precisam coincidir com um trecho visível; todos os pontos do caminho permanecem dentro da zona segura. O fuzz rejeita caminho inválido antes de avançar a simulação. |

| 55 | O grafo de navegação é reutilizado enquanto o mundo não muda | O loop integrado mantém um `NavigationGraph` por snapshot. `issue_with_graph`, `update_with_graph` e `replan_or_reenter_with_graph` recebem esse snapshot, incluindo as chamadas internas do Pure Pursuit; após todas as mutações de janela de um tick, o grafo é reconstruído uma única vez e compartilhado pelo replanejamento e pela troca de superfície. Os métodos sem argumento de grafo são apenas atalhos para chamadas isoladas/testes. |
| 56 | Equivariância de `apply_frame_delta` também é propriedade gerada | Além do teste determinístico de 240 ticks, um proptest configurado por `PROPTEST_CASES=10000` gera deslocamentos e durações variáveis, verificando corpo, quadris, joelhos, pés, casco de apoio, heading e velocidades com tolerância espacial `1e-9`. |

| 57 | Invariantes cinemáticas do Estágio 3 são verificadas no loop de cenários e no fuzz | `invariants.rs` centraliza zona segura do corpo, pé dentro da tela, distância do pé <= `R_max` sem folga adicional, deslocamento do corpo e passo da pata no referencial relativo (tolerância numérica `1e-9`), erro transversal e giro estacionário. O fuzz também valida caminho visível e erro transversal por tick. |

| 58 | Toda distância positiva até um trilho visível gera conector de reentrada | `attach_dist` governa carregamento/troca de superfície, não elimina o deslocamento corpo→trilho. Objetivos iniciais e replanejamentos permanecem em `Reentering` até percorrer o conector, sem anexação antecipada nem teleporte; distância zero permite anexação imediata. |
| 59 | O Pure Pursuit usa velocidade real para `Ld` e velocidade comandada para `omega_des` | `Ld=clamp(nav_k_ld*|v_real|, nav_ld_min, nav_ld_max)` acompanha a velocidade medida; `omega_des=clamp(v_des*kappa, ±max_omega)` não zera a direção no instante de partida. Teste cobre ambos os casos. |


| 60 | Uma lacuna positiva de oclusão não pode ser preenchida por EPS geométrico ou deduplicação do grafo | O candidato corrigido4 expande conservadoramente o intervalo removido em espaço físico, usa intervalos visíveis estritos e deduplicação por arredondamento de máquina para não criar aresta através de trecho oculto. O limite de folga da marcha continua 6 px. A execução Fedora que motivou a correção está em `artifacts/input/fedora43-stage3-run-20261208-171418.log`; a confirmação do candidato corrigido4 depende de nova suíte real. |
| 61 | O limiar de deduplicação do conector de rota e o limiar do estado `Reentering` são o mesmo (`PATH_POINT_EPS=1e-8`) | Um conector removido por `push_unique` não pode continuar mantendo o navegador em `Reentering`. A correção não encurta um conector representado no path e não permite teleporte. |
| 62 | Em `Turning`, `omega_des = clamp(erro_de_rumo, ±gait_yaw_rate)` e `max_omega` permanece só o teto do corpo | Saturar o giro no lugar em `max_omega` (1,2 rad/s) gira o corpo enquanto um grupo inteiro fica plantado e a folga de 6 px quebra. O `spin` certificado usa 0,12 rad/s. Esse valor vira `gait_yaw_rate` da espécie, em rad/s, e limita os dois ramos de `Turning`. A marcha e o alvo do pé do Estágio 2 não mudam. |
| 63 | A navegação integrada de `generic` usa `gait_yaw_rate = 0.08` rad/s também em movimento | O limite de 0,12 rad/s passou do primeiro canto do fuzz, mas a retomada em `Following` chegou a 0,61 rad/s. Depois de limitar simultaneamente a velocidade linear em curva, 0,12 ainda deixou folga de 5,918 px em outro giro. 0,08 rad/s, já usado nos cenários curvos da marcha, passou nas três seeds e preservou pelo menos 6,719 px nos cenários de mundo. |
| 64 | Alvo de seguimento 2 px para dentro da zona segura e realinhamento de reentrada abaixo de 5° | O seguimento após o giro ultrapassava a borda da zona segura. A margem atua apenas no alvo de direção. O alinhamento mais preciso evita a retomada lenta pelo conector após fechar uma janela. |
| 65 | O limiar de 0,8 se aplica à eficiência de translação | Aprovado pelo usuário. A eficiência total permanece no relatório, junto com o tempo de giro estacionário. A janela móvel continua contribuindo para a distância mundial percorrida. |

## Estágio 3.1 — candidato, pendente de certificação

- 66: régua canônica em `species/canon.ron`; tamanho físico somente em `spider-bridge`; carregadores históricos preservados para os experimentos wide.
- 67: registry dimensional fail-closed; normalização offline não sobrescreve originais; tempo reservado 1.
- 68: envelope explícito com COM fornecido, host poligonal e folga corporal de 6 u. Invariantes antigas continuam ativas. Margem usa o maior alcance/extent.
- 69: novo desenho somente como prévia; nenhuma alteração de snapshot aceita ainda. Consulte `docs/ESTAGIO3_1.md`.

## Estágio 4 — preparação

- 70: `spider-runtime` é o pipeline compartilhado de cenários, fuzz e controle canônico. O controlador motor persiste por aranha.
- 71: A fachada consulta a mesma rota que a emissão do comando. Eventos derivam de transições reais, e a troca de fonte motora passa por repouso observado.
- 72: `Run` fica bloqueado. A primeira sondagem (45 u/s) reprovou 15 de 90 combinações pela margem de folga. O teto e as tabelas de corrida aguardam certificação. Ver `docs/ESTAGIO4.md`.
- 73: A2.1 substitui o critério da decisão 72. O gate exige reta e guinadas até ±0,08 rad/s em todas as entradas e acelerações. Passaram 45 e 60 u/s. A escada parou em 80 u/s. O candidato de 54 u/s aguarda validação de navegação.
- 74: A2.2 substitui a decisão 73. O gate de velocidade usa 180 u/s². As acelerações superiores são diagnósticas. A bisseção e o desconto de 10% produziram o candidato de 225,9 u/s. Run permanece bloqueado pelas falhas de navegação documentadas em ESTAGIO4.md.
- 75: Renovar circuitos antes do horizonte de frenagem. Em corrida, medir eficiência contra a distância atingível com aceleração e frenagem, mantendo o indicador bruto no CSV. O limite de 0,8 e a avaliação histórica até 45 u/s continuam ativos. Run fica disponível no perfil generic validado a 60 Hz.
- 76: A2.3 fixa Run em 200 u/s abaixo da transição de emergência observada em 208,6–208,7. Sprint de 225,9 u/s permanece experimental. O giro estacionário em Run usa 0,20 rad/s em função da margem observada no fuzz. A referência de eficiência passa a ser explícita por cenário.
