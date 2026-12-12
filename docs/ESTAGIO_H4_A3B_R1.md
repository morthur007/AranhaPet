# H4 A3b-R1 — Retomada e responsividade cinemática

## Evidência de entrada

A3b Fedora `reEUDA`: os três perfis passaram aceleração, downshift, upshift
e Stop. Phidippus e Trochosa não retomaram (600 ticks imóveis, 2400 rejeições
cada); Latrodectus completou todos os segmentos. As rejeições foram de
interferência espacial e de sustentação, não de compilação.

## Correção

- Candidatos de velocidade incluem comandos positivos abaixo do primeiro
  incremento saturado do integrador.
- Em baixa velocidade e com todas as patas apoiadas, uma transação especulativa
  pode mudar a prioridade da tetrada. A escolha não altera âncoras.
- Se nenhuma tetrada puder iniciar, uma única pata pode executar um contato
  corretivo com deslocamento corporal positivo. Reutiliza o filtro de alcance,
  suporte e cooldown do A2b. A previsão espacial de swing e de Stop permanece
  obrigatória. O próximo grupo não é lançado automaticamente no touchdown
  desse contato.
- Não há neutralização automática no repouso. Não há mudança de massa, energia,
  velocidade corporal por atribuição ou relaxamento de gates.
- Se o limite existente de 3 ticks imóveis for excedido com comando positivo,
  o ensaio registra FAIL imediatamente, sem repetir o estado por 600 ticks.

## Responsividade

O integrador atual tem uma aceleração máxima simétrica. O primeiro candidato
usa `max(accel_original, cap/0.4s)`, seguido do ponto médio e do original se
necessário. São hipóteses cinemáticas a serem testadas, não dados biológicos.
Não são alterados os RONs H2.3 nem o integrador, e não há redução do cap ou
da amplitude nominal para obter aprovação. Cada candidato passa pela mesma
suite A3b; a primeira aprovação é selecionada. Se todos falharem, a última
falha é mantida como evidência principal e o gate continua FAIL.

`a3b-acceleration.tsv` registra todos os candidatos executados, e
`governor-segments.tsv` registra deslocamento de Stop e ticks de frenagem
do corpo (separados da espera de relaxamento de pose). As tentativas
rejeitadas permanecem em `stride-calibration/a3b-acceleration-attempts/`.
O perfil escolhido ainda não é uma alteração do perfil funcional em produção.

## Validação

Executar `cargo fmt --all` e `bash tools/run_stage24_h4_a3b_checks.sh`.
Exigir os três perfis aprovados, inclusive as duas retomadas anteriores.
Preservar os requisitos de distância, tracking, alcance, suporte, folga,
aceleração e ausência de paradas involuntárias.
A4 só deve ser iniciado depois da evidência dinâmica de aprovação.
