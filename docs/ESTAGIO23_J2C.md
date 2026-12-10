# J2c — execução temporal experimental do salto

Base remota de referência: `beb3e84d1ba075d92134fd7ac836d01230980a00`.

## Contrato

`spider_bridge::jump_runtime::JumpRuntime` é um proprietário opt-in do Runtime,
Simulation, Navigator, World, grafo e SpatialRuntime. A marcha B6 e seus hosts
existentes não são ativados/desativados automaticamente por este código.

1. A aplicação solicita `NavCommand::Stop` e aguarda postura parada e neutra.
   `begin_jump(rail_id, distance, tolerance)` aceita alvos de 20 a 100 u e
   tolerância positiva até 10 u (também menor que o alvo, como no J2b). A
   distância é do centro inicial ao final, incluindo recuo e recuperação.
2. A busca J2b, o preflight estático de todas as poses e o pouso planar/3D são
   realizados integralmente antes de publicar o salto. A entrada deve respeitar
   o cooldown da marcha. Falha preserva estado, relógio e hash.
3. Cada `tick` ativo devolve `Tick::Jump` com exatamente 16 amostras consecutivas
   a 960 Hz. O índice `pose.tick` das amostras é local ao salto; `JumpTick.tick`
   e `clock()` são globais a 60 Hz. A amostra inicial (índice zero) pode ser
   lida por `pose()` após `begin_jump`. Não existe `FrameReport` planar em voo:
   zero apoios é legítimo. O estado planar intermediário não é acessível.
4. O endpoint já validado é instalado no último tick. O hash diferencia o salto
   de transporte ou marcha; registra corpo, alvos dos pés e contatos em cada
   substep e a postura final. Contadores de contato registram uma soltura e
   um pouso por pata; o último contato é arredondado para o tick envolvente.
   A configuração e alternância da marcha são preservadas, sem reinicializar
   o relógio. O observador 3D é neutralizado e comparado à geometria final antes
   da partida. A auditoria terrestre mantém seu histórico; não recebe amostras
   de voo. `ground_ticks + jump_ticks == clock()` nesta sessão nova.
5. A aplicação emite novo Goal apenas após retorno ao chão. Não se permite
   mudar meta, iniciar outro salto, retomar ou emitir Stop durante o salto.
   Não há abortagem dinâmica, teleporte ou frenagem aérea instantânea.

## Mundo e limites

A execução J2c é sobre snapshot estático: a geometria real da janela pode mudar
fora da simulação, mas o mundo interno fica congelado durante o salto, desde
Prepare até Recover. Move/Resize/Close são enfileirados em ordem (até 1024
entradas). A fila não é um simulador de plataformas móveis. No pouso com fila
pendente, o apoio é liberado explicitamente, para que uma janela não transporte
retroativamente a aranha. O primeiro tick terrestre seguinte tenta aplicar
as mudanças pela transação original. Se falhar, conserva a fila e o estado;
`take_deferred_inputs` devolve o lote à aplicação para reconciliação explícita.
Se a fila lotar, o lote excedente fica com o chamador; este pode avançar com
`[]` e entregar o restante após o pouso. A política de desktop em tempo real
(mundo modificado durante o voo, cancelamento antes de lançamento e reentrada
sobre apoio móvel) ainda precisa de uma especificação própria.

O caminho normal da marcha neste novo proprietário adiciona validação do
Envelope em uma cópia descartável, além das transações já existentes. Isto
pode custar mais que a execução B6; não há garantia de latência em tempo real.
A busca de parâmetros J2b é síncrona, para experimentos, não um planejador
certificado para o orçamento de um frame. Não se alteram os parâmetros físicos
nem as restrições anatômicas do J2b. Não há integração automática de Jump com
BrainHost, EcoSession, captura, fuga ou política de energia nesta rodada. Esses
contratos dependem de resultados desta validação e do fechamento do B6.

## Validação

```sh
cargo fmt --all
cargo test --locked -p spider-bridge --test jump_runtime
bash tools/run_stage23_j2c_checks.sh
```

Cinco regressões: igualdade amostra-a-amostra ao plano offline, clock e
contatos, handoff e marcha posterior, Move diferido sem carry retroativo,
preflight rejeitado sem mutação, lote inválido preservado, repetição de salto
sem reset de relógio. O exemplo `jump_active` executa 6 combinações (20/50/100 u
em 0/90 graus), incluindo 15 ticks de Hold após pouso e 120 de marcha. Cada
trajetória é exportada a 60 Hz; `ticks.csv` mantém os 16 substeps por tick.
O gate não é certificação de inteligência nem de colisões contínuas.
