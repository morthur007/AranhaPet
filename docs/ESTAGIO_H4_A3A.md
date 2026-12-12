# H4 — A3a: admissão de velocidade amostrada

A2b encerrado no escopo Stop: 11/12 pontos fixos aprovados, Run de Phidippus
regius (0,90 BL/s) permanece não certificado. Não alterar a matriz histórica.

A3a separa a reserva de planejamento (10 u) do mínimo espacial (8 u).
Mantém a auditoria de cada frame e toda previsão Stop/swing do A2b.
Testa Run, se necessário desce em quatro intervalos até Walk, sempre
valida Walk separadamente, e exige no mínimo cinco ciclos completos por
pata em regime >=95% da velocidade pedida. A amplitude planejada pode
mudar e é registrada. As configurações nominal e swing curto são apenas
candidatos, não garantias. Não supor monotonicidade ou interpolação.

`TARGET_PASS` significa execução do alvo Run original no novo ensaio;
`DERATED` significa um ponto inferior efetivamente executado e aprovado.
Nenhuma redução recebe o rótulo de Run aprovado.

O governador por estado, com prazos de levantamento, previsão de contatos
comprometidos e fallback Stop válido, permanece A3b. A3a não certifica
transições entre pontos nem elimina a previsão 3D.
