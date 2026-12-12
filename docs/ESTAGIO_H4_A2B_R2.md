# H4 A2b R2 — marcha e frenagem espacial

Base executada: a0862385e2ab5fe7f945fc3b49e9edd8c746124a + A2b local,
arquivo stage24-h4-a2b-resultados-fedora43.tar.gz, artifacts/stage24-h4-a2b-aG93xl.

## Evidência

7/12 casos PASS, sem regressões sobre A02. Os cinco casos restantes:
* Phidippus run-target: swing-tail, root 11, tick 37, R4 reach 6.781532 u.
* Trochosa pull-paced: swing-tail, root 63, tick 76, L2/L3 gap 1.264160128 u.
* Trochosa run-target: stop-tail, root 58, tick 72, R1/R2 gap 2.688591023 u.
* Latrodectus pull-paced: swing-tail, root 60, tick 67, L4 femur/body -0.208816342 u.
* Latrodectus pull-mid: swing-tail, root 69, tick 76, L4 femur/body -0.058165280 u.

## Correções

A busca por eventos passa a atender também ao swing normal. Ela mantém
a trajetória original como primeira proposta e permite apenas retarget
C1 durante Walk; o levante explícito continua restrito ao Stop. Para um
swing corrigido, cada estado intermediário deve possuir um Stop completo
admissível. O replay aplica as mesmas edições e verifica FrameReport e
fase, sem reduzir a velocidade solicitada ou aceitar um frame inválido.
O plano de swing não substitui o certificado de Stop. O Stop real
continua executando a própria previsão certificada. Um levante atrasado
dentro de um swing editado não pode sobrescrever o plano ainda ativo.

A busca de Stop inclui alternativas adicionais de trajetória e não termina
só porque a primeira rodada não melhorou o tick de falha. Limite de
128 tentativas por ramo, até dois eventos. O fracasso permanece fracasso.
A busca finita não prova que todas as trajetórias são recuperáveis.

Se o caso original não passar, há até 24 variantes de fase, curvatura,
duração máxima, inicialização e política de touchdown. Não há redução
de velocidade, alteração anatômica, relaxamento de margem ou mudança
do stroke nominal congelado. Variantes com stroke diferente são rejeitadas
antes da simulação. Uma alternativa só substitui o caso publicado após
passar a duração completa, Stop e auditoria 3D, com ciclos completos
observados em todas as patas. As tentativas ficam em stride-repairs,
com search.tsv, configuração e evidência de execução; o original não
é apagado. A seleção do perfil de marcha é experimental, não uma
certificação de um limite global de velocidade.

## Gate

stop_regressions, run_boundary e regressions são todos obrigatórios.
regressions exige exatamente 12 resultados únicos, PASS e parâmetros
coincidentes; não há exceção para o Run da papa-mosca. O gate anterior
de seleção de cadência permanece. A auditoria espacial integral não
foi removida. O custo da pesquisa pode aumentar em casos rejeitados;
os casos inicialmente aprovados não entram na busca de configuração.

Validar com cargo fmt --all e tools/run_stage24_h4_a2b_checks.sh.
Estado do patch antes de execução no Fedora: IMPLEMENTED_PENDING_VALIDATION.
