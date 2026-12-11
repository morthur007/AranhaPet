# H2.4-R3 — Calibração da marcha da papa-mosca

Base: `2d7ef195bc2ebe3722e66705f0a59eaa8fdb5c09` (R2 testado).
R2: 14/15 cenários aprovados. A caminhada de Phidippus regius rejeitou o
pedido do tick 41 por falta de reserva de alcance de L4 no Stop especulativo
do tick 47 (7.871721 u < 8 u). O grupo A entrou em swing no tick 33.

## Intervenção isolada

- Apenas o exemplo de pesquisa recebe variantes de `step_threshold`, ordem
  inicial A/B e, quando declarado, duração máxima de swing. Os comprimentos,
  inserções, volumes, raios, IK e as velocidades solicitadas não mudam.
- Baseline-18 conserva o scheduler do R2 sem a nova previsão de continuidade.
  As outras duas espécies continuam com este controle, sem ajuste.
- O grupo B contém L4. Antecipá-lo por limiar e ordem inicial é uma hipótese
  fixa de prioridade, não uma arbitragem dinâmica global por alcance. A
  ordem alternada posterior e o protocolo de giro permanecem no motor real.
- 8 variantes adicionais (limiares de 12/15/18 u e, em três delas, duração
  máxima de swing de 0.20/0.18 s). Cada variante roda os mesmos cinco
  cenários do R2, com recuperação, sem fallback de velocidade ou postura.
- No início de um swing durante Creep/Walk, a variante prevê a continuação
  ao comando solicitado até todas as patas inicialmente em swing completarem
  sua transição, ou até o final programado do comando. Todos os frames
  usam os mesmos gates espaciais. A cauda Stop completa continua sendo
  exigida para CADA tick aceito (inclusive durante recuperação).
- Uma previsão que falhe rejeita o pedido sem mutar estado confirmado e
  grava o próprio ramo especulativo. Sem movimento ou velocidade inventados.

## Escolha e gate

Uma variante com previsão de continuidade só é elegível se os cinco
cenários passarem, com as metas originais de deslocamento, giro e passos.
Entre as elegíveis, escolhe-se a maior média dos oito comprimentos de passo
medidos no Walk (distância entre apoios consecutivos, em BL, incluindo
recuperação). Empate: ordem declarada. Não é otimização global nem prova de
resistência; a seleção é offline e não configura nenhum runtime de produção.
O controle histórico não é selecionável. Sem candidata elegível: FAIL,
`selected.txt` indica NONE e o replay principal mostra o baseline.

A seleção deve passar junto dos cinco ensaios da aranha-lobo e dos cinco da
viúva-negra, mais os gates de formatação, estático, trace_test, Clippy e
workspace. São 55 ensaios de pesquisa (45 da papa-mosca + 10 controles das
outras espécies), dos quais a seleção final representa 15. Falhas de
variantes rejeitadas não são falhas do conjunto escolhido. O teste existente
R1/R2 conserva o caso de falso positivo planar e a previsão espacial de
Stop, e ganha a previsão da extensão de L4 sob continuação e a verificação
que os ajustes de grupo não afetam o template legado.

## Artifacts

`tools/run_stage24_h24_checks.sh` escreve `artifacts/stage24-h24-r3-*`.
O index principal mostra as três espécies. Em
`phidippus_regius/calibration/` ficam `summary.tsv`, `selected.txt`,
`index.html` e os nove diretórios individuais com todos os replays, inclusive
falhas. `gait-trial.txt` identifica a configuração. `*-stop-tail.tsv` e
`*-swing-tail.tsv` são ramos NÃO executados; o HTML distingue ambos. Registros
A contêm nome da pata, margem do IK (u) e distância raiz-pé dividida pelo
comprimento total. Quando vierem de IK não limitado, o replay os identifica
como diagnóstico, não como geometria admissível. Nenhuma previsão ausente
é reconstruída visualmente.

Não reduzir as margens de 8 u de alcance e 6 u de cápsulas. H3/H4 ainda
precisam investigar adaptação dinâmica de cadência, prioridade de grupo e
passada a velocidades mais altas, integração e custo de tempo real.
