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

## A2.1 · Envelope de marcha medido

Cada degrau combina três entradas, acelerações de 180, 360 e 720 u/s² e onze guinadas assinadas, incluindo zero. A aprovação exige os 45 casos com |ω| ≤ 0,08. A partir de zero, cada sentido admite somente a sequência contínua de células aprovadas por todas as entradas e acelerações. A sondagem chama o motor diretamente para observar inclusive comandos que o runtime cortaria.

| v (u/s) | Obrigatórios | Limite negativo (módulo) | Limite positivo | Menor folga obrigatória | Maior raio/R_max | Maior velocidade do pé/900 |
|---:|---:|---:|---:|---:|---:|---:|
| 45 | 45/45 | 0,12 | 0,12 | 10,058 u | 97,65% | 32,19% |
| 60 | 45/45 | 0,12 | 0,08 | 8,603 u | 98,28% | 48,29% |
| 80 | 38/45 | sem reta segura | sem reta segura | 3,605 u | 100,77% | 70,78% |

As sete falhas obrigatórias a 80 u/s ocorreram após frenagem. Duas foram a 360 u/s² e cinco a 720 u/s². Na reta a 720 u/s² a folga caiu a 5,230 u. A velocidade máxima de pé ficou abaixo do limite e o raio máximo ultrapassou o alcance em parte da amostra. O raio de curva sozinho é insuficiente para prever a falha. A 45 u/s e +0,12 rad/s (375 u) todas as entradas passaram. A 80 u/s e +0,08 rad/s (1.000 u) houve violações, inclusive físicas. A escada parou antes de 100 u/s.

O candidato calculado é 60 × 0,9 = 54 u/s. A validação de navegação nessa velocidade continua pendente e Run permanece bloqueado. O governador usa 0,12 até 45 u/s e o mínimo direcional 0,08 acima de 45 até 60 u/s, rejeitando velocidades superiores. A tabela da espécie continua limitando o navegador. Cada corte de Walk incrementa clamped_events. Turn estacionário segue o motor.

O CSV mede a execução completa, incluindo prefixo e frenagem. Cada entrada usa 600 ticks de comando, precedidos por repouso ou 127 ticks de reta a 45 u/s, com ou sem frenagem até zero. A distância de parada soma os deslocamentos reais. physical_ok e margin_ok classificam a folga mínima em 6 e 8 u. O status também exige as demais invariantes. O tick da menor folga e a primeira falha são registrados separadamente. A fração de swings no piso conta inícios individuais por pata. emergency_steps conta os inícios em que a pata estava na faixa de emergência de alcance. duty_factor é a fração de amostras pata-tick em stance. O log run-envelope.log contém os limites por sinal e o candidato.

O cérebro, ecossistema e certificação de navegação aguardam o Checkpoint A. A aprovação visual do Estágio 3.1 permanece aberta.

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
