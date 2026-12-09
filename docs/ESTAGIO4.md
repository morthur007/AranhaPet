# Estágio 4 · Runtime canônico e gate de corrida

Base local `7c754feb7e676b7db28629e23a008f30b9f3486b`, de `morthur007/AranhaPet`.

## A0 · Pipeline

`spider_runtime::Runtime::tick` recebe a simulação, o navegador, o mundo, o grafo e as mudanças canônicas do tick. Aplica o lote de janelas de forma atômica, reconcilia transporte e apoio, atualiza o grafo e replaneja uma vez. Depois consulta o navegador, emite uma intenção e executa um tick com o controlador motor persistente. O relatório expõe o frame, a decisão, o transporte e os resultados das verificações geométricas da rota. Os runners mantêm as verificações por cenário de apoio, pés, folga, erro transversal e deslocamento.

Cenários, espelhos, fuzz e os ensaios de escala passam pela mesma chamada. Espécies históricas sem `MotorConfig` mantêm o caminho legado com `Simulation::step`. A fronteira de desktop converte `ScreenWorldInput` em `WorldInput`; movimento usa vetor livre e resize usa pontos com translação.

O executável continua se chamando `spider-world`, agora fornecido pelo pacote `spider-runtime`. Os tipos RON e carregadores continuam em `spider_world::scenario`; as funções de execução, observação e fuzz ficam em `spider_runtime::scenario`.

## A1 · Navegação e arbitragem

- `Navigator::plan_cost` devolve `GraphPath.total_cost` em u usando os mesmos pontos de encaixe e nós temporários do comando. O conector inicial corpo→trilho fica fora desse custo.
- `Runtime::issue` publica a troca de objetivo no próximo tick bem-sucedido. Uma rejeição mantém a rota ativa. O replanejamento por alteração do mundo também informa a troca. `events()` vale para o último tick bem-sucedido.
- `Arrived` e `Blocked` reportam entradas nos estados do navegador. `Reentered` marca conclusão da reentrada pelo controle. `SupportTransferred` segue o contador de transferências planejadas. `SupportReleased` vem da reconciliação do lote de janelas.
- `Walk` usa o cruzeiro da espécie, 45 u/s para `generic`. `Creep` limita o cruzeiro a 15 u/s. `Run` é recusado. A seleção de pace usa a lei de lookahead corrente.
- `walkable` mede o maior intervalo visível contíguo contra o produto do alcance canônico pela fração fornecida pela espécie.
- O árbitro aceita navegação, `Face` e `Hold`. Em mudança de fonte, a intenção é `Stop` até o corpo assentar; a nova fonte recebe o próximo tick. `BodyStatus` apresenta repouso, fase motora e `turn_entry`. `Face` usa o erro de rumo com sinal do navegador, a taxa estacionária configurada e a tolerância angular do motor. O estado de alinhamento de `Face` fica em `RuntimeFrame.control`.

## A2 · Resultado da sondagem de corrida

O primeiro degrau, 45 u/s, executou 90 combinações a 60 Hz: 3 acelerações, 10 guinadas assinadas e 3 entradas. Cada combinação pediu 600 ticks de marcha com guinada constante, com prefixos de repouso, pós-frenagem ou marcha reta. O ensaio usa `MotorController` e o esqueleto `generic`. A coluna de frenagem no CSV soma os deslocamentos efetivamente produzidos por `MotorIntent::Stop` após o trecho. É uma medida do motor, distinta da distância percorrida sob a lei de aproximação do navegador.

| ω em rad/s | Casos aprovados | Menor folga |
| --- | ---: | ---: |
| −0,30 | 3/9 | 5,717 u |
| −0,20 | 6/9 | 6,560 u |
| −0,12 | 9/9 | 8,955 u |
| −0,08 | 9/9 | 10,213 u |
| −0,04 | 9/9 | 10,845 u |
| +0,04 | 9/9 | 10,845 u |
| +0,08 | 9/9 | 10,058 u |
| +0,12 | 9/9 | 8,659 u |
| +0,20 | 6/9 | 4,912 u |
| +0,30 | 6/9 | 0,870 u |

Resultado: 75/90. Os 15 primeiros erros de caso foram quedas de folga abaixo da margem de 8 u. Houve casos abaixo do limite físico de 6 u. O runner para no primeiro degrau reprovado. O protocolo mede um prefixo por combinação; não extrapola cobertura de fases, guinadas intermediárias ou trajetórias de navegação. Os degraus de 60 a 300 u/s, a checagem de reta/curva/circuito em corrida, o ajuste de lookahead e a publicação de `v_run_max`, `safe_omega`, `brake_distance`, `accel_time` e `turn_cost` ficam pendentes.

O cruzeiro legado preserva o teto de guinada móvel de 0,06 rad/s da tabela vigente. A menor folga da sondagem ocorreu sob um comando experimental que excede esse teto. Para continuar A2, a decisão em aberto é aceitar um envelope mais estreito e certificar seus degraus ou reabrir a marcha em dados. Cérebro, temperamentos, ecossistema, soak e etograma aguardam o Checkpoint A. A aprovação visual do Estágio 3.1 e a aceitação do snapshot ainda aguardam confirmação.

## Respostas à seção 15

1. O FNV usa `f64::to_bits` para pose e pés por tick. A assinatura do cenário também usa os bits das janelas e dos pontos da rota final. O arquivo Fedora registra 180 hashes iguais. O teste faz ida e volta canônico → tela → canônico com fixtures e translação zero. Nesses dados o arredondamento do round-trip preservou o hash observado. Para escalas fora das potências de dois, o gate compara o trace com tolerância e apenas registra o hash.
2. A navegação já calculava `wrap_pi((target - body.pos).angle() - body.heading)`. Essa expressão agora está disponível em `spider_world::navigation::signed_heading_error` e é usada por `Face`.
3. Sim. A consulta imutável compartilha a seleção da origem e usa `plan_goal` em cópia do grafo, com nós temporários. O teste de reta mede 420 u e compara o navegador antes e depois.
4. `YawTable.moving` é um vetor ordenado com velocidade positiva e cobertura da última célula até `v_cruise`; o formato aceita células acima de 45 u/s. `MotorConfig` contém parâmetros do giro estacionário, preparação e recuperação e não tem células por velocidade. As medições de aceleração, distância de frenagem e custo de giro exigem dados próprios quando houver gate aprovado.

## Execução

```bash
bash tools/run_stage4_checks.sh
```

O diretório impresso em `ARTIFACTS` contém a verificação Rust, o relatório dos 18 cenários e dos 3 pares de fuzz de 10.000 ticks, o ensaio de escala e o CSV da sondagem. Código de saída 2 identifica um gate de corrida aberto após as regressões. O Estágio 4 ainda depende de aprovação experimental e visual.
