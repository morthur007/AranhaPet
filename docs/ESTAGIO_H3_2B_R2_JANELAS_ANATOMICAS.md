# H3.2b-R2 — Janelas longitudinais por pata

Base: diff local de `stage24-h32b-UCdNZf`, HEAD 338826f434d07c0e97d5e05916a7fc2c376fb895.

## Problema reproduzido

A distância absoluta ao home disparava novamente o swing de um pé ainda
adiantado. No R1, L1 de Latrodectus wide-140 repetia deslocamentos de 12,79 u
após deslocamentos de 74,78 u; L1 de Trochosa wide-100 repetia 16,24 u após
78,23 u. Não era falha de colisão planar.

## Planejamento

Para a cadeia reduzida de IK, sejam A e B os comprimentos efetivos dos
pares fêmur/patela e tíbia/metatarso; c = coxa + trocânter + tarso/sqrt(2).
A distância radial horizontal admissível é limitada pela equação
(r-c)^2 + (h-z_foot-tarso/sqrt(2))^2 <= (A+B-reserva)^2.
A estimativa usa o pior extremo vertical e o limite de deslocamento da raiz
do modelo H3.1. Intersecta-se o anel radial com a reta longitudinal do
home, mantendo o componente conectado que contém a postura neutra.

Cada pata recebe PEP e AEP próprios; a diferença planejada S é comum.
O limite da corda usa o orçamento de comprimento do arco e da velocidade
já existente. A busca discreta (0,5 u de amplitude, três AEP por pata)
verifica o COM e o centro do prosoma dentro de cada tetrápode nos dois
extremos de S. Não é otimização contínua nem prova de segurança de toda
a trajetória: o IK, as colisões 3D, os apoios e as previsões de swing e Stop
continuam obrigatórios. A primeira leva de swings tem antecipação de
fase, e a frenagem planeja para o home em vez de novos alvos distantes.
Os perfis de controle e os giros mantêm o caminho anterior.

O orçamento de atraso de lift-off cobre as defasagens intra-grupo e um
tick. Não certifica o tempo de espera pelo grupo oposto: a previsão
dinâmica existente verifica essa condição. A busca pode encontrar um
intervalo mais curto que o pedido, ou rejeitar um intervalo impossível.
Não se alteram anatomia, margens de alcance e colisão ou velocidade
corporal solicitada.

## Execução e evidência

`cargo fmt --all && bash tools/run_stage24_h32b_checks.sh`

Além dos controles, as variantes wide e as duas variantes wave usam a
nova janela. Acrescentam-se wide-240-fit-fast e wide-240-fit-soft.
Cada ensaio creep/walk planejado gera `*-window.tsv` (ou
`*-window-error.txt` se não há plano). O TSV registra amplitude pedida,
amplitude planejada, intervalos geométricos individuais, PEP/AEP,
reserva de atraso e limite de corda. O replay continua utilizando as
posições executadas de fato; os arquivos de Stop e swing não são
modificados. Não interpretar S planejado como passada medida.
A seleção continua usando os gates anteriores e passadas medidas.
Os testes adicionais cobrem a interseção do anel, a sustentação nos dois
extremos e a regressão do pé adiantado disparando novo swing.

Pendente: compilação Rust e validação dinâmica no Fedora. Não há
certificação de run, curva simultânea ou transição caminhada/giro.
