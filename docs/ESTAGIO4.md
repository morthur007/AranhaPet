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
- `Walk` usa o cruzeiro da espécie, 45 u/s para `generic`. `Creep` limita o cruzeiro a 15 u/s. `Run` usa 225,9 u/s no perfil generic validado a 60 Hz. A seleção de pace usa a lei de lookahead corrente.
- `walkable` mede o maior intervalo visível contíguo contra o produto do alcance canônico pela fração fornecida pela espécie.
- O árbitro aceita navegação, `Face` e `Hold`. Em mudança de fonte, a intenção é `Stop` até o corpo assentar; a nova fonte recebe o próximo tick. `BodyStatus` apresenta repouso, fase motora e `turn_entry`. `Face` usa o erro de rumo com sinal do navegador, a taxa estacionária configurada e a tolerância angular do motor. O estado de alinhamento de `Face` fica em `RuntimeFrame.control`.

## A2.2 · Escada de velocidade e navegação

O gate exige 15/15 a 180 u/s² em repouso, após frenagem e em movimento, com ω de 0, ±0,04 e ±0,08 rad/s. As colunas de 360 e 720 u/s² informam a sensibilidade à aceleração. Cada combinação executa até 600 ticks de comando após o prefixo e mede a frenagem pelo deslocamento real. Falhas de execução reprovam a combinação.

A escada passou até 250 u/s e falhou em 300. A bisseção com resolução de 1 u/s encontrou 251 aprovado e 252 reprovado (13/15). A bisseção amostra uma fronteira local e não prova monotonicidade. A nova amostra de 225,9 u/s (90% de 251) passou 15/15, 5/15 e 0/15 nas três acelerações. O candidato anterior de 54 u/s foi descartado. A configuração com motor rejeita aceleração acima de 180 u/s².

O runner grava run-envelope.csv por ensaio e run-tables.csv por velocidade. safe_omega é o menor limite contínuo entre os dois sentidos na grade testada. accel_safe é a maior aceleração da sequência aprovada desde 180. Células vazias indicam ausência de aprovação ou medida. A distância de frenagem e o tempo de aceleração vêm da reta a partir de repouso, inclusive para degraus reprovados. A 225,9 u/s medimos 139,875 u e 1,267 s. Os avisos indicam qualquer caso obrigatório a 180 com velocidade do pé acima de 85%, raio acima de 99% ou todos os swings no piso. O candidato disparou o aviso de velocidade do pé.

## Navegação e eficiência em corrida

O perfil de corrida é montado em memória a partir da configuração generic a 60 Hz. O runtime verifica parâmetros de navegação, marcha, geometria das patas, pares vizinhos e limites do corpo na construção. O teto móvel do navegador permanece em 0,06 rad/s. O governador limita Walk a 0,12 rad/s até 225,9 u/s.

O circuito renovava a volta a 20 u do fim da polilinha. No tick 45.059 o corpo ainda estava a 225,9 u/s, com 23,63 u de rota e um canto a 39,13 u. O próximo canto estava fora do percurso conhecido. A renovação agora antecipa a distância de frenagem pela lei do navegador mais dois ticks de reserva, mantendo o mínimo histórico. O erro máximo caiu de 100,745 para 0,046 u nos dois sentidos em 50.000 ticks.

O CSV mantém a eficiência bruta, distância própria dividida pelo produto do cruzeiro pelo tempo de translação. A corrida acima de 45 u/s usa uma referência de distância fisicamente atingível para o gate de 0,8. Entre giros estacionários, somamos por tick o menor entre o cruzeiro, a velocidade atingível desde o repouso e a velocidade compatível com a frenagem até o fim do trecho, multiplicado por dt. O último trecho considera a velocidade terminal observada. O cálculo usa a velocidade nova, como o integrador. O gate histórico segue ativo até 45 u/s.

| Percurso | Eficiência bruta | Eficiência atingível | Erro máximo |
|---|---:|---:|---:|
| Reta | 0,570 | 0,934 | 0 u |
| Aproximação de 15° | 0,525 | 0,926 | 0 u |
| Circuito | 0,604 | 0,920 | 0,046 u |

As curvas sintéticas de ±15° medem erro e folga diretamente pelo runtime. O erro máximo foi 4,173 u, com folga mínima de 8,837 u. Esses ensaios complementares não calculam eficiência. A aprovação visual do Estágio 3.1, o cérebro e o ecossistema permanecem pendentes.

## Respostas à seção 15

1. O FNV usa `f64::to_bits` para pose e pés por tick. A assinatura do cenário também usa os bits das janelas e dos pontos da rota final. O arquivo Fedora registra 180 hashes iguais. O teste faz ida e volta canônico → tela → canônico com fixtures e translação zero. Nesses dados o arredondamento do round-trip preservou o hash observado. Para escalas fora das potências de dois, o gate compara o trace com tolerância e apenas registra o hash.
2. A navegação já calculava `wrap_pi((target - body.pos).angle() - body.heading)`. Essa expressão agora está disponível em `spider_world::navigation::signed_heading_error` e é usada por `Face`.
3. Sim. A consulta imutável compartilha a seleção da origem e usa `plan_goal` em cópia do grafo, com nós temporários. O teste de reta mede 420 u e compara o navegador antes e depois.
4. `YawTable.moving` é um vetor ordenado com velocidade positiva e cobertura da última célula até `v_cruise`; o formato aceita células acima de 45 u/s. `MotorConfig` contém parâmetros do giro estacionário, preparação e recuperação e não tem células por velocidade. As medições de aceleração, distância de frenagem e custo de giro exigem dados próprios quando houver gate aprovado.

## Execução

```bash
bash tools/run_stage4_checks.sh
```

O diretório impresso em `ARTIFACTS` contém a verificação Rust, o relatório dos 18 cenários e dos 3 pares de fuzz de 10.000 ticks, o ensaio de escala e o CSV da sondagem. Código de saída 2 identifica um gate de corrida aberto após as regressões. A aprovação amostrada cobre os percursos executados.
