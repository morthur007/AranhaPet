# H4 A4 — execução e gates

## Baseline antes do A4

HEAD local `a086238`, com as alterações de A2b–A4 baseline preservadas
até `63a1162` no bundle anterior. O controlador e o probe coincidem com
a execução A3b `stage24-h4-a3b-DBfMvk`. Fmt, Clippy, suíte do workspace
(10 000 casos por propriedade), cenários A3b e replays passaram.
O benchmark analítico reexecutado em `stage24-h4-a2b-jG41q5` mediu
31 525 previsões/s (integração de Stop e oito consultas de alcance).
O baseline A3b mediu 3 508 amostras 3D/s, 45,4 previsões completas/s
e 153 757 chamadas de motor/s. Os custos de preview são inclusivos.

O código mantém integração corporal isolada, calcula uma margem
radial nominal mais um envelope para pose, e faz escolha de recuperação
por eventos em clones. O A3b é um executor do probe, com replay de
Stop certificado a cada estado de movimento aceito. O preditor de
10 u ordena comandos, e o auditor de 8 u é a autoridade física.
O teste do envelope demonstra limite inferior frente ao radial nominal
nas amostras testadas, e a auditoria espacial ainda é necessária.

A matriz A2b exige 12 pontos. O A3b certificou Phidippus a 0,7425 BL/s,
enquanto o ponto de 0,90 BL/s (stroke 44,155726495 u) falha na matriz
A2b. A execução atual reproduziu o caso congelado: horizonte do swing,
tick 37, R4 com 6,781532 u de alcance. O arquivo `walk.tsv` em
`phidippus_regius/stride-calibration/run-target` registra a reprovação.
Esse ponto continua obrigatório e distinto dos tetos do A3b.

## Implementação experimental

`WalkPhaseConfig` recebe (S) em u, o fator de apoio β e oito
defasagens em fração de ciclo. O relógio acumula o deslocamento efetivo
do corpo, inclusive na frenagem. O agendador alterna as tetradas por
slots separados por (S/2); o contato pendente fica ancorado até o
avanço da defasagem. O swing ativo continua em tempo para preservar
o trajeto quando o comando muda. Sua duração nominal no levante é
((1-β)S/v), sujeita aos limites de duração e de velocidade do pé.
O Stop cancela apenas os levantes ainda pendentes, conserva as âncoras
e mantém o mecanismo A2 de levante prioritário durante a frenagem.

O A1 inclui no prazo os slots de grupo e os offsets pendentes, usando
um limite otimista para a espera e reavaliando a cada tick.
As janelas longitudinais e a auditoria 3D A2–A3 continuam a validar
apoio, contatos futuros e recuperação. O fallback A3 só comita um
plano a partir da pose atual. O relógio não altera a cinemática do
corpo nem o modo de produção. O horizonte certificado de movimento
continua sendo o swing previsto e a recuperação de Stop, sem uma
certificação conjunta antecipada de dois swings consecutivos.

O primeiro candidato usa a largura da janela como hipótese inicial
para (S), β de 0,60 para Phidippus e Trochosa e 0,70 para Latrodectus,
arredondados do baseline. Os oito offsets ficam zerados nesta comparação.
O teste de núcleo cobre uma defasagem não nula, imobilidade da âncora,
replay determinístico e cancelamento por Stop. Medimos (S) efetivo
pelos touchdowns, separado da excursão em apoio. Não foi avaliada
reprodutibilidade bit a bit entre plataformas.

## Falhas encontradas

- A pista de teste quadrada tinha 3 000 u positivos e limitava a retomada
  mais longa de Trochosa antes de alcançar o grupo esperado. A pista
  retilínea de transições agora é dimensionada pelo horizonte máximo
  do cenário, mais a reserva de Stop. A validação de borda da produção
  e o envelope geométrico permanecem ativos.
- Na matriz com A4, Phidippus a 0,90 BL/s passou pela falha original de R4,
  mas encontrou L4 com 7,971199 u numa previsão de Stop originada no tick
  56. O teste `stop_search_includes_the_leg_in_the_frozen_reach_failure`
  reproduziu que a busca de reparo descartava a pata indicada pelo IK.
  A busca passa a incluir essa pata e os eventos de touchdown de outras
  patas como oportunidades de liberação, com a mesma auditoria.
- A propriedade `pose_envelope_does_not_overstate_radial_margin` testa
  deslocamentos admissíveis do quadril e bob positivo. A comparação
  nominal com o IK bruto mantém tolerância de (10^{-6}).

## Transições e desempenho

Execução pareada `stage24-h4-a4-PjQatm` no mesmo binário, ligando
apenas o modo de fase entre a referência e o candidato. Taxas inclusivas
de preview usam chamadas por segundo, e a taxa do experimento usa todos
os ticks executados por tempo de parede. O limiar de comparação do ensaio
é de 10% na taxa total.

| Componente | Referência /s | A4 /s |
|---|---:|---:|
| Amostra 3D | 3 405,340 | 3 405,101 |
| Previsão completa | 43,526 | 42,957 |
| Tick de motor dentro da previsão | 140 628,717 | 141 271,418 |
| Tick do experimento | 45,643 | 44,633 |

O benchmark analítico isolado mediu 30 648 previsões/s no candidato
contra 31 525 antes das alterações. A taxa total caiu 2,21% e passou
no limiar adotado. Os três perfis mantiveram 100% da distância de
referência e zero ticks involuntários com velocidade nula.

| Espécie | Ticks móveis com Stop previsto | Faixas de fase | Entradas consecutivas do mesmo grupo | Margem mínima (u) |
|---|---:|---:|---:|---:|
| Phidippus regius | 1 021 | 12/12 | 0 | 11,055 |
| Trochosa ruricola | 1 031 | 12/12 | 0 | 15,720 |
| Latrodectus occidentalis | 1 034 | 12/12 | 0 | 14,093 |

| Espécie | Ciclo efetivo (BL) | Apoio (BL) | β medido | Swing (s) | Frequência/pata (Hz) | Oito apoios antes → depois |
|---|---:|---:|---:|---:|---:|---:|
| Phidippus regius | 0,278 | 0,166 | 0,599 | 0,150 | 2,673 | 23,3% → 19,3% |
| Trochosa ruricola | 0,565 | 0,341 | 0,604 | 0,183 | 2,160 | 20,0% → 21,3% |
| Latrodectus occidentalis | 0,570 | 0,398 | 0,697 | 0,383 | 0,789 | 32,0% → 39,3% |

A linha de oito apoios e os valores de marcha usam o trecho estável
de `fast-start`. Mais tempo com oito apoios na viúva é uma pendência
de naturalidade. Os TSVs preservam ciclos e desvios por pata e por
segmento, incluindo as janelas com ciclos insuficientes.

## Veredito do gate

A matriz preservou velocidade e stroke nos 12 casos congelados e passou
11. A única reprovação continua sendo `phidippus_regius/run-target`
em 0,90 BL/s e 44,155726495 u. Com A4 e a correção da busca, o Stop
previsto a partir do tick 56 ainda viola L4 no tick 74, com 7,971199 u.
O governador com o perfil amostrado de 0,7425 BL/s continua aprovado.

O diagnóstico isolado no caso exato mostrou 84 propostas. Setenta e
sete foram rejeitadas pelo filtro radial/de apoio. As sete alternativas
que passaram desse ponto transferiram o primeiro erro para L3 no
tick 63. Uma busca experimental com um segundo evento a partir da
falha alternativa também não encontrou certificado válido. A expansão
diagnóstica e a hipótese de relaxar a monotonicidade da pré-triagem
conservadora não foram incorporadas. A causa demonstrada é o conflito
entre os prazos das duas âncoras sob a mesma frenagem. A busca finita
não estabelece um limite físico absoluto de velocidade.

O A4 fica em revisão pelo gate obrigatório. O caminho a validar é
antecipar a transferência conjunta de L3/L4 antes de comprometer a
passada, preservando sustentação, velocidade do pé e a prova 3D
de Stop para a trajetória resultante. A5–A7 dependem desse gate.

Evidência reproduzível em `tools/run_stage24_h4_a4_checks.sh`.
O diretório `artifacts/stage24-h4-a4-PjQatm` contém a matriz,
o scorecard, o benchmark pareado, os replays e os logs de validação.
