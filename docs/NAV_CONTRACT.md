# NAV_CONTRACT — interface entre comportamento, navegação e motor

**Estado:** documentação pré-Estágio 4; nenhuma alteração de implementação autorizada por este documento.
**Baseline auditada:** `4a7707eaa5752fa9088658e481cfa34b65291374`, `morthur007/AranhaPet`.
**Convenções:** x/y em unidades lineares do mundo (hoje px), y para baixo; heading/omega em rad/rad·s⁻¹, sentido positivo horário; `dt = 1/60 s` nos cenários certificados. `s` em um trilho é comprimento de arco, não coordenada normalizada. `path_s` refere-se à polilinha da rota atual, não ao `s` do trilho.

## 1. API existente (normativa para a baseline)

`crates/spider-world/src/navigation.rs`:

```rust
pub enum NavCommand {
    Goal { rail: String, s: f64 },
    Follow { rail: String, dir: i8 },
    Stop,
}

impl Navigator {
    pub fn issue(&mut self, world: &World, body_pos: Vec2,
                 command: NavCommand, config: &NavConfig) -> Result<(), String>;
    pub fn issue_with_graph(&mut self, world: &World, graph: &NavigationGraph,
                            body_pos: Vec2, command: NavCommand,
                            config: &NavConfig) -> Result<(), String>;
    pub fn update(&mut self, world: &World, body: Body, config: &NavConfig,
                  dt: f64, tick: u64) -> Result<ControlOutput, String>;
    pub fn update_with_graph(&mut self, world: &World, graph: &NavigationGraph,
                             body: Body, config: &NavConfig,
                             dt: f64, tick: u64) -> Result<ControlOutput, String>;
    pub fn samples(&self) -> &[NavSample];
    pub fn replan(&mut self, world: &World, body_pos: Vec2,
                  config: &NavConfig) -> Result<(), String>;
    pub fn replan_or_reenter_with_graph(&mut self, world: &World,
                                      graph: &NavigationGraph, body_pos: Vec2,
                                      config: &NavConfig) -> Result<(), String>;
}
```

As assinaturas acima são transcrições das interfaces, não um bloco Rust a compilar. Não existe método público denominado `go_to`, `cancel`, `path_cost` ou `set_segment_speed` no `Navigator` atual.

### 1.1 Objetivo (`go_to` conceitual)

```rust
navigator.issue_with_graph(
    &world, &graph, simulation.body.pos,
    NavCommand::Goal { rail: rail_id, s: goal_s }, &nav_config,
)?;
```

O trilho deve existir, `s` deve estar em trecho visível e deve haver caminho no grafo. `rail` é o ID do trilho (`screen`, `window:<id>`). A origem é a projeção de apoio válida, quando disponível, ou uma projeção visível selecionada pela lógica do mundo. Um conector inicial de reentrada pode ligar a posição do corpo ao trilho. Não é uma API de movimento livre para coordenadas XY. `Follow` percorre um trilho com `dir = +1` ou `-1`; não tem critério de chegada de um `Goal` e a continuação em trilho fechado é replanejada/reancorada.

`Ok(())` em `issue*` significa que a chamada retornou sem erro, não que a aranha chegou nem necessariamente que o plano tem dois pontos: o código pode terminar em `Blocked` para uma rota degenerada. Consultar `state`. A emissão de um comando modifica estado do navegador antes de todas as validações de planejamento; não pressupor rollback atômico de um `Err`. O chamador deve tratar erros e decidir se mantém, cancela ou bloqueia a intenção; a futura fachada deve especificar atomicidade. Não há ID de requisição nem fila de objetivos. Um novo comando substitui o anterior.

### 1.2 Cancelamento (`cancel` conceitual)

```rust
navigator.issue_with_graph(
    &world, &graph, simulation.body.pos, NavCommand::Stop, &nav_config,
)?;
```

Limpa a rota e o alvo de giro do navegador; `NavState::Idle` é imediato no comando de parada. O apoio não é necessariamente solto; `Stop` não é `release_to_world`. Continue executando ticks; `MotorIntent::Stop` freia e, quando necessário, recupera a postura antes de retomar outra intenção. Não reinicialize `Simulation` nem `MotorController`. `Idle` não significa corpo já parado ou patas estabilizadas. Não há hoje evento `Cancelled` nem confirmação pública separada de parada física; pode-se observar `Body.vel`, `Body.omega`, `Simulation::turn_entry()` e `MotorController::phase()`. A marcha em parada normal usa a tolerância de assentamento normal, não necessariamente o home preciso de um giro. Uma soltura/reentrada depende de alterações reais no mundo, não do mero cancelamento.

## 2. Pipeline obrigatório da integração certificada

`scenario.rs:402–423`, `motor.rs:138–216`, `navigation.rs:461–790`.

1. Aplicar mudanças do mundo. Reconciliar transporte via `Navigator::reconcile_window_change`, que pode usar `Simulation::apply_frame_delta`; não transladar o corpo por fora. Reconstruir o grafo quando a geometria mudar, replanejar se necessário.
2. Usar `update_with_graph` com a pose real, o mesmo snapshot de mundo/grafo e o tick seguinte da simulação. O navegador produz comandos; não altera a pose.
3. Mapear `Turning` para `MotorIntent::Turn { omega: output.omega_des }`; `Following`/`Reentering` para `MotorIntent::Walk { v: output.v_des, omega: output.omega_des }`; demais estados para `MotorIntent::Stop`. Manter um `MotorController` persistente por aranha, inicializado com o `MotorConfig` da espécie. `load_species` carrega `species/motor/<nome>.ron` se existir e também a tabela `species/yaw/<nome>.ron`. Para `generic`, ambas estão presentes.
4. Executar exatamente um tick motor por tick de simulação, em caso de sucesso. Observar frame real, erros/invariantes, estado físico e suporte. Não confundir a intenção com a resposta física.

```rust
// Esquema da integração; world/graph/nav_config/motor já existentes.
let output = navigator.update_with_graph(
    &world, &graph, simulation.body, &nav_config,
    simulation.dt, simulation.tick + 1,
)?;
let intent = match output.state {
    NavState::Turning => MotorIntent::Turn { omega: output.omega_des },
    NavState::Following | NavState::Reentering => MotorIntent::Walk {
        v: output.v_des, omega: output.omega_des,
    },
    _ => MotorIntent::Stop,
};
let frame = motor.step(&mut simulation, intent)?;
```

**Atenção:** `Navigator::step_simulation()` (`navigation.rs:1129–1147`) ainda chama diretamente `Simulation::step` e não mantém/usa `MotorController`. Não utilizar esse atalho para a espécie genérica com o motor rotacional habilitado: não corresponde ao pipeline certificado de `scenario.rs`. O motor protege a execução rotacional por cópia/validação antes de confirmar o tick; a caminhada normal mantém o contrato legado (inclusive retorno de frames com violações), portanto o chamador deve verificar o frame e tratar falhas. Um erro do motor não faz rollback das alterações de mundo ou do navegador feitas antes dele.

## 3. Estados e observabilidade atuais

| NavState | Semântica |
|---|---|
| `Idle` | Sem comando ativo após Stop; não implica repouso físico. |
| `Following` | Seguindo a rota/trilho. |
| `Turning` | Navegador pede parada e alinhamento; pode incluir frenagem e preparação sem yaw efetivo. |
| `Reentering` | Conector para retornar a trecho visível. |
| `Arrived` | Goal com `remaining < goal_tolerance` (6 px) e `abs(body.vel) < 1.0 px/s`; não implica recuperação completa. |
| `Blocked` | Rota inviável/degenerada ou fim sem continuação; pode decorrer de erro tratado pelo chamador. |

`MotorPhase` é independente de `NavState`: `Walking`, `Braking`, `PrepareTurn`, `Turning`, `Recover`. `Walking` também é o estado usado em repouso normal. A reversão do sentido durante `Turning` e o cancelamento de um giro iniciam recuperação antes da execução de nova intenção; não inverter yaw instantaneamente. O motor não é um planner de alvos angulares: `Turn { omega }` é intenção por tick, o chamador decide quando parar. O motor limita o yaw a ±0,30 rad/s e usa o grupo inicial da espécie. Taxas angulares maiores não são autorizadas por este contrato.

| Fonte existente | Dados / unidade |
|---|---|
| `Navigator.command/state/support/path/reentering` | Comando atual; estado; `World` ou `Surface(String)`; polilinha em px; flag. |
| `ControlOutput` | `v_des` px/s, `omega_des` rad/s, `state`, `cross_track_error` px, `curvature` rad/px, `target: Option<Vec2>` px, `nav_ld` px, `path_s` px, `remaining` px. |
| `NavSample` / `samples()` | Histórico por tick: estado, erro transversal, velocidades pedidas, curvatura. Não inclui todos os campos de ControlOutput nem MotorPhase. |
| `MotorController::phase()` | Fase motora após tick; não é evento de navegação. |
| `FrameReport` | Pose real, tick, patas, grupo ativo, apoio, violações. |
| `ScenarioMetrics` / `TurnEvent` | Relatório de cenário: contagens de transferência/soltura, distância de frame_delta, eficiência, eventos de giro efetivo com start_tick/ticks/angle_rad. Não é API de eventos em tempo real. |
| `reconcile_window_change` | `Result<bool,String>` indica aplicação de transporte; suporte antes/depois permite detectar soltura. |

Não existe `NavEvent` público, stream de eventos, `request_id` ou `BlockedReason` estruturado. `transfer_count` é `pub(crate)`, não disponível como API externa geral. Uma comparação de `SupportFrame` não distingue todos os casos de soltura/reentrada/troca no mesmo tick: observar reconciliação e transferência separadamente, quando necessário. Um `Turning` sem omega efetivo não é evento de rotação. Não derivar chegada física de `NavState::Arrived` sozinho. `samples()` cresce a cada registro; para um pet de longa duração, uma política de retenção/consumo é uma extensão futura, não uma garantia atual.

## 4. `path_cost`: significado real e acesso

`NavigationGraph::shortest_path(start: usize, goal: usize) -> Option<GraphPath>` (`graph.rs:203`) usa A*, com custo de arco linear em px e heurística de distância euclidiana. `GraphPath` contém `node_ids`, `edge_rails`, `points`, `total_cost: f64`. `dijkstra_path` é oráculo de teste. Os nós são extremos de trechos visíveis, vértices e interseções, mais nós de origem/objetivo inseridos no grafo temporário por `plan_goal` — **não existe espaçamento de amostragem em px**. As arestas ligam arcos consecutivos visíveis; uma conexão de custo zero pode representar a mesma posição.

`RoutePlan` inclui `graph_path: Option<GraphPath>`, `points`, `start_projection`, `goal_projection`, `reenter_distance`; `plan_goal` é privado e o `Navigator` guarda a polilinha, não um `GraphPath` consultável por um método público. Portanto não existe consulta pública e não-mutante de custo completo para um `Goal` arbitrário. Não usar `nearest_node()` como substituto exato: os nós temporários, a visibilidade e a conexão de origem importam.

Distinções:

- `GraphPath.total_cost`: soma dos custos do grafo, incluindo conexões de projeções temporárias, excluindo o conector inicial corpo→trilho. Unidade px, não segundos.
- Comprimento da polilinha `sum(path[i].dist(path[i+1]))`: custo geométrico observável da rota atualmente emitida; inclui o conector quando presente. Para Follow inclui a continuação acrescentada ao plano; não é custo de horizonte infinito.
- `ControlOutput.remaining`: arco restante segundo a projeção atual; pode mudar com replanejamento e, em laços ou cruzamentos, a projeção não é uma garantia de progresso monotônico.
- Nenhum desses valores inclui explicitamente o tempo de preparar/girar/recuperar, aceleração, espera por suporte ou risco. Não é ETA nem custo de energia. Para custo de distância sob escala global, `cost' = k*cost`. Tempo estimado deverá ser uma grandeza separada.

## 5. Velocidade alvo por trecho

### Baseline: o que é possível hoje

`NavConfig.v_cruise` é o teto global passado em cada atualização. Não há campo por aresta/trecho, anotação de velocidade na rota ou setter dedicado. Um chamador pode usar uma cópia do `NavConfig`, alterar apenas `v_cruise` para um teto positivo não superior ao certificado e fornecê-la à atualização daquele tick. Deve preservar a tabela angular, o motor, a aceleração e as demais restrições; `NavConfig::validate()` roda no update. A seleção do trecho pelo chamador deve corresponder ao snapshot da rota, não a um índice que ficou obsoleto após replanejamento. Para parar, usar Stop, não `v_cruise=0` (inválido).

Isso limita **o comando** imediatamente, não a velocidade física: `Body::update` limita `dv` por `max_accel * dt`. O código não antecipa hoje a redução da velocidade antes de uma futura zona lenta; é responsabilidade de uma futura política de perfil de velocidade. Não modificar `Body.vel` nem `FrameReport`, e não sobrescrever só `v_des` mantendo `omega_des` antigo, porque isso altera a curvatura. A tabela de guinada em movimento é consultada pela velocidade medida e pelo sentido da curvatura; não extrapolar para além de 45 px/s nem tratar 0,30 rad/s estacionário como autorização em movimento. Alterar o cruzeiro pode mudar a métrica de eficiência; manter um denominador/referência explicitamente definido em testes.

### Proposta para Estágio 4 (não implementada)

Perfil de velocidade vinculado a uma revisão de rota ou a intervalos de arco de um trilho, com identificação inequívoca de direção/ocorrência no caminho. Cada limite é em px/s (ou unidade normalizada futura), validado contra o envelope da espécie. O navegador deve calcular o menor teto solicitado entre cruzeiro, perfil local, restrições futuras de frenagem e curvatura. A antecipação da zona lenta precisa levar em conta a velocidade de entrada exigida, a distância restante e a mesma lei de aceleração/frenagem; precisa de regressões de tick discreto antes de ser autorizada. Não atribuir essa capacidade à baseline. Não introduzir um novo algoritmo geométrico neste documento.

## 6. Frenagem e vértices (algoritmo atual)

Fonte: `navigation.rs:578–790`, `body.rs:78–88`, espécie `generic.ron`.

- `v_cruise = 45 px/s`, `max_accel = 180 px/s²`, `a_brake = 0.8 * max_accel = 144 px/s²`. O fator 0,8 é adimensional, diferente da eficiência mínima 0,8.
- `vertex_turn_angle = 20°` (comparação estrita `angle > threshold`), `vertex_tol = 8 px`, `goal_tolerance = 6 px`.
- Vértice interior preciso: motor habilitado, sem reentrada, waypoint dentro da zona segura recuada em 2 px. Captura `c = min(vertex_tol, 0.05 px)`. Em outras situações (borda da tela, reentrada ou legado), usar distância de arco e tolerância de 8 px.
- `d_arc = max(s_vertex - projection.s, 0)`, `d_phys = dist(body.pos, waypoint)`, `v = abs(body.vel)`.

Para vértice interior preciso:

```
d_brake = max(d_phys - v*dt, 0)
v_limit = min(v_cruise, d_phys/dt, sqrt(2*a_brake*d_brake))
```

A reserva de um tick é calculada com a velocidade medida; o segundo teto impede pedir deslocamento maior que a distância restante num tick. A captura é pela distância física `d_phys <= c`. O arco usado para selecionar o próximo vértice é recuado por `c + 2*EPS` para não perder o vértice por igualdade/arredondamento. Depois do giro, há liberação do vértice, mantida até deixar a vizinhança.

Para a aproximação antiga/borda:

```
d_brake = max(d_arc - vertex_tol, 0)
v_limit = min(v_cruise, sqrt(2*a_brake*d_brake))
```

Captura por `d_arc <= vertex_tol`. Na chegada a Goal há ainda `sqrt(2*a_brake*max(remaining-goal_tolerance,0))`. A menor restrição prevalece.

Exemplo a 45 px/s: a distância contínua correspondente à lei de frenagem é `45²/(2*144) = 7.03125 px`; o interior reserva também `45/60 = 0.75 px`, total de referência 7.78125 px para começar a reduzir o comando a essa velocidade; o legado reserva `vertex_tol=8`, total 15.03125 px. A 25 px/s são 2.170139 px e 0.416667 px de reserva, total 2.586806 px no interior; 10.170139 px no legado. São limiares da lei de comando, não promessa de distância física exata de parada em qualquer estado. O corpo usa a velocidade nova para transladar com o heading anterior, e só então atualiza heading; `dv = clamp(v_des - vel, -max_accel*dt, +max_accel*dt)`. A 60 Hz o máximo por tick é 3 px/s. Não existe aceleração angular independente no corpo.

Quando capturado, o navegador solicita `v_des=0`, alinha ao segmento de saída, aguarda `abs(v) < 1e-8 px/s` com motor (legado: `v_giro_max=1 px/s`). Com motor: `omega_des=clamp(error/dt, -0.30, 0.30)`; tolerância angular de saída 1e-6 rad. O motor prepara a postura e escolhe o grupo direcional antes da guinada, depois recupera; a intenção de caminhada volta após o alinhamento, mas pode aguardar recuperação. Na marcha em movimento, mantém a lei atual:

```
Ld_nominal = clamp(nav_k_ld*abs(v), nav_ld_min, nav_ld_max)
Ld = max(target_s-projection.s, EPS)
kappa = 2*sin(alpha)/Ld
v_des = min(v_limit, yaw_limit/abs(kappa))   # se abs(kappa) > EPS
omega_des = clamp(v_des*kappa, -yaw_limit, yaw_limit)
```

`nav_k_ld=1.5 s`, `nav_ld_min=40 px`, `nav_ld_max=120 px`. O alvo é limitado ao vértice/fim e recuado para dentro da zona segura quando necessário. `yaw_limit` vem da tabela discreta de movimento (limite global genérico 0,06 rad/s; entre zero e 15 px/s a célula vizinha estacionária da tabela antiga mantém 0,01 rad/s). Valores em células exatas usam o teto global; entre células, o menor dos vizinhos, sem interpolação. Alinhar em repouso quando a curvatura reduziria a velocidade e `abs(alpha)>=5°` é um caminho existente. Não reutilizar `max_stationary_omega` para calcular curvas em movimento.

## 7. Interface desejada para o comportamento (proposta, não API atual)

Os nomes e tipos seguintes são proposta de fachada, sem mudança de implementação neste trabalho. A fachada possuirá/manterá o Navigator, MotorController e estado de execução; não é necessário que todos esses métodos pertençam ao Navigator puro. `NavContext` é contexto de leitura com mundo/grafo/pose/config do tick; o tipo ainda não existe. A confirmação de custo e a emissão de um comando devem usar o mesmo snapshot/revisão, ou invalidar o preview.

```rust
// ESBOÇO DE CONTRATO, NÃO COMPILÁVEL COM A BASELINE.
struct RailGoal { rail: String, s: f64 }
struct RequestId(u64);
struct RouteRevision(u64);
struct SpeedLimit { rail: String, s_start: f64, s_end: f64, max_v: f64 }
struct PathCost { graph_distance: f64, reentry_distance: f64,
                  route_distance: f64 }

fn go_to(&mut self, ctx: &NavContext, goal: RailGoal)
    -> Result<RequestId, NavError>;
fn cancel(&mut self, ctx: &NavContext, request: RequestId)
    -> Result<(), NavError>;
fn path_cost(&self, ctx: &NavContext, goal: &RailGoal)
    -> Result<PathCost, NavError>;
fn set_segment_speed(&mut self, request: RequestId, revision: RouteRevision,
                     limit: SpeedLimit) -> Result<(), NavError>;
fn drain_events(&mut self) -> Vec<NavEvent>;
```

A representação de um trecho pode precisar de direção e ocorrência da aresta; o esboço usa intervalo de trilho apenas para ilustrar. Não assumir que um ID de nó sobreviva a uma reconstrução do mundo. Custo de caminho inexistente é erro explícito, não zero. O cancelamento deve ser idempotente para o request certo e nunca cancelar acidentalmente um comando mais recente. `go_to` aceita objetivo, não espera a chegada. Separar erro de planejamento, estado bloqueado, rejeição motora e cancelamento. Um preview não pode alterar o mundo, o motor ou o navegador ativo. A futura API deve definir o que ocorre se `Goal` deixar de existir: hoje `replan_or_reenter_with_graph` pode substituir Goal por Follow visível; a fachada precisa notificar a perda/alteração do objetivo, não apresentar isso como chegada.

Eventos desejados (todos propostos): `Accepted`, `RoutePlanned`, `Replanned`, `StateChanged { from, to }`, `MotorPhaseChanged`, `TurnStarted`, `TurnFinished/Interrupted`, `SupportTransferred`, `SupportReleased`, `Reentered`, `Arrived`, `Blocked`, `CancelRequested`, `Stopped`, `Failed`. Cada evento deve ter tick e request/revisão quando aplicável, dados medidos (por exemplo, ângulo realmente girado), e ser emitido uma vez na transição, não a cada tick. `Stopped` deve distinguir parada física de recuperação; `Arrived` deve documentar se significa critério atual ou chegada física completa. Cancelamento/reversão durante swing deve conservar o comportamento validado do motor. A forma concreta dos tipos e política de retenção dos eventos ainda precisam ser decididas.

## 8. Escala e critérios de aceitação antes do cérebro

O contrato atual é em unidades lineares do mundo, hoje px; não pressupor que px físico do desktop seja uma unidade anatômica fixa. A normalização futura deve transformar os parâmetros lineares, incluindo `gait.k`, a tabela de velocidades, tolerâncias físicas e custos. Tempos e omega permanecem fixos. Curvatura transforma por 1/k; produtos vetoriais, por k². A margem `ceil(R_max)+margin_extra` quantiza a zona segura e não é equivariante exatamente. As tolerâncias que misturam dimensões precisam ser separadas ou aplicadas em coordenadas canônicas. Não modificar golden/snapshots da baseline para ocultar regressão.

Proposta de gate: comparar escala 1 com 0.1, 0.25, 0.5, 2 (e fatores não inteiros) em cenários equivalentes, normalizando posições, alcances, velocidades, custos e tolerâncias; comparar sequência de estados, grupos, transições e ticks, sem exigir igualdade dos hashes brutos de coordenadas f64. Revalidar folga mínima normalizada de 8 px, limite físico normalizado de 6 px, eficiência, visibilidade, transferências, cancelamentos e rotação estacionária. Fazer testes de ambiente fixo separadamente (aranha menor no mesmo desktop não é a mesma transformação global). A escala de tela/renderização deve ser separada da escala de mundo. Nenhuma dessas novas certificações foi executada nesta auditoria.
