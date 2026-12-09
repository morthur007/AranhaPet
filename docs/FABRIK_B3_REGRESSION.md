# FABRIK — contraexemplo da regressão B3

Base `c8d1bfab082dca5673a84134f398173cca8bd7cb`, Rust 1.100.1, log
`b2/regression/previous/tests.log` no TAR `stage4-b3-fedora43.tar.gz`.
A propriedade `reachable_converges_keeps_lengths_and_root` falhou após
5291 casos: 50000 iterações, erro final 0.000022995281881367327 u.
Os comprimentos e a raiz passaram `check_chain` antes da asserção de
convergência. O contraexemplo foi incorporado diretamente ao teste unitário;
não depende da existência de um arquivo proptest-regressions local.

Uma reprodução independente das passadas FABRIK, com Python/f64, observou
erro 0.00002299528188 em 50000 iterações e erro <= 1e-9 na iteração 79849.
Isso não comprova a execução Rust. Aumenta-se somente o orçamento da
propriedade de alcance geral para 200000; os 10000 casos, a distribuição,
a tolerância de 1e-9 e os testes analíticos de dois segmentos são mantidos.
O caso explícito exige que 50000 ainda reporte não-convergência e que o
novo orçamento alcance o alvo mantendo todas as invariantes.

Não altera `fabrik()` nem chamadas de produção, nem marcha, IK de duas
barras, snapshots ou hashes. Trata-se de uma revisão explícita do contrato
de teste (orçamento de iterações), não de uma prova de convergência em
qualquer cadeia alcançável. Se a propriedade falhar novamente, preservar
outro contraexemplo e investigar, sem pular ou afrouxar a tolerância.
