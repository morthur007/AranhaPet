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

## A2.2 · Escada de velocidade e navegação

O gate exige 15/15 a 180 u/s² em repouso, após frenagem e em movimento, com ω de 0, ±0,04 e ±0,08 rad/s. As colunas de 360 e 720 u/s² informam a sensibilidade à aceleração. Cada combinação executa até 600 ticks de comando após o prefixo e mede a frenagem pelo deslocamento real. Falhas de execução reprovam a combinação.

A escada passou até 250 u/s e falhou em 300. A bisseção com resolução de 1 u/s encontrou 251 aprovado e 252 reprovado (13/15). A bisseção amostra uma fronteira local e não prova monotonicidade. A nova amostra de 225,9 u/s (90% de 251) passou 15/15, 5/15 e 0/15 nas três acelerações. O candidato anterior de 54 u/s foi descartado. A configuração com motor rejeita aceleração acima de 180 u/s².

O runner grava run-envelope.csv por ensaio e run-tables.csv por velocidade. safe_omega é o menor limite contínuo entre os dois sentidos na grade testada. accel_safe é a maior aceleração da sequência aprovada desde 180. Células vazias indicam ausência de aprovação ou medida. A distância de frenagem e o tempo de aceleração vêm da reta a partir de repouso, inclusive para degraus reprovados. A 225,9 u/s medimos 139,875 u e 1,267 s. Os avisos indicam qualquer caso obrigatório a 180 com velocidade do pé acima de 85%, raio acima de 99% ou todos os swings no piso. O candidato disparou o aviso de velocidade do pé.

A navegação experimental acrescenta células em memória ao perfil da espécie e preserva o teto móvel de 0,06 rad/s. O governador limita Walk a 0,12 rad/s até o candidato. Pace::Run segue bloqueado. Os arquivos run-navigation.csv e run-navigation.log registram a validação após a escada.

- Reta e cenário histórico de aproximação com rumo inicial de 15° chegaram com erro transversal zero. A eficiência de translação foi 0,5698 e 0,5251, abaixo de 0,8.
- Uma polilinha sintética com curva de 15° nos dois sentidos chegou com erro máximo de 4,173 u e 1,325 u na velocidade candidata. Este ensaio registra violações de frame e rota, sem medir a folga adicional de 8 u.
- O circuito de 50.000 ticks e seu espelho ultrapassaram 10 u no tick 45.075 e atingiram 100,745 u. Na velocidade candidata o erro máximo foi 0,014 u e o lookahead efetivo variou de 21,96 a 120 u. Os resultados apontam para uma falha fora do cruzeiro pleno. A causa ainda exige diagnóstico.

A aprovação visual do Estágio 3.1, a certificação de navegação, o cérebro e o ecossistema permanecem pendentes.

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
