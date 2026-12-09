# Estágio 4 — B2: correção de política e gates comportamentais

Base de execução: `703381f70ad90e68b22007479a791895563aeb97`, identificada pelo TAR `stage4-brain-fedora43.tar.gz`. O GitHub main consultado ainda estava em `71f8c25ce9d2e7d384b98e07f19faf4dd0a2d8eb`. Os fontes B1 examinados são os dois patches entregues (01 corrigido + 02), antes de `cargo fmt` local; não foi possível recuperar o commit B1 do GitHub. Nenhum core/world/runtime, golden ou RON original de espécie é alterado. Run continua 200 u/s, Sprint indisponível; nenhuma marcha à ré ou giro em movimento novo.

## Evidência B1

- 12 traces, 10.800 ticks; menor folga 8,837475526 u na mosca pousada. As três variantes capturaram no tick 328, confirmação no tick 329.
- O estímulo rápido original só existe nos ticks 0–59. Freeze termina no tick 192 (generic), 180 (bold) e 204 (shy); medo no primeiro tick normal 0,148786358 / 0,198786358 / 0,098786358. Logo o B1 não testava ameaça persistente, mas comprova ausência de Flee. O novo caso testa explicitamente a permanência do estímulo após ele parar.
- Quiet: 600 ticks Rest/Approach em cada variante, nenhum Hold.
- O código B1 exigia chegada ao refúgio inteiro antes da chegada da ameaça; só havia vértices e pontos médios. O cálculo do custo em reta não incluía aceleração desde repouso. Rest excluía destinos próximos e não tinha limite de viagem. Observe exigia o pulso de chegada e repouso simultâneos, embora o motor possa terminar a recuperação depois do pulso.
- O runner B1 não era totalmente sem asserções: checava primeira ação e captura da mosca. As checagens eram insuficientes para comportamento sustentado.

## Política B2

1. Reflexo conserva ID da ameaça percebida. Cursor que se aproxima arma a defesa; se parar perto, continua sendo evidência de risco até desaparecer, afastar-se ou ser observado em retirada. Se invisível, só o track conhecido e a sua confiança decrescente sustentam a ameaça; não há leitura onisciente dos estímulos. A histerese usa os limiares existentes. Soltura de suporte é evento separado. Estado persistido inclui o ID (default None para saves B1). Ameaça iminente sem saída continua Freeze; não forçar corrida contra o cursor. Flee comprometido mantém destino durante deslocamento, salvo chegada, falha, invalidade de rota, prazo ou nova ameaça que torne a saída inadequada.
2. Flee considera vértices/refúgios e pontos de staging ±0,5R e ±R sobre o intervalo visível do trilho próximo. Usa o A* e o conector existentes, não extrapolação em XY. Pontos de staging têm `stimulus=None, refuge=false`; não entram em Rest/Explore. Exige direção inicial afastando-se da ameaça, endpoint com aumento de separação superior à tolerância e ETA conservador menor que a chegada estimada. Adiciona rampas medidas de Run a uma saída reta e reserva de parada; o custo de giro não é reduzido. Não é prova de evasão: trajetórias do agressor e cantos intermediários ainda não são simulados na decisão.
3. Quiet após defesa/reentrada é Rest/Hold no local. Rest não quiet pode caminhar para refúgio com custo estimado ≤5 s; se já perto ou não houver refúgio curto, mantém Hold. Energia só recupera quando fase Hold e repouso confirmado. Observe/Investigate reconhecem Face concluído pelo nível arrived + stopped, não pela coincidência entre pulso e recuperação. Groom consome tédio quando em execução; a animação continua reservada.
4. Observe pesos 0,52 generic e 0,55 bold/shy; Groom 0,75 nos três e considera saciedade, relaxamento, energia, tédio e curiosidade baixa. São valores candidatos, não calibração etológica. Investigação só projeta estímulos não-presa a distância ≤0,5R do trilho. Presa nova só é escolhida quando percebida no tick, não por candidato stale associado a track de memória. Caça confirma ID/nutrição no tick seguinte, captura não automática. Após comer com fome alta e sem nova presa é razoável continuar busca exploratória; descanso é governado por energia/quiet, não um ato obrigatório após toda captura.
5. Sem mudança de constantes mecânicas, limites de colisão, dados de marcha, navegação, motor ou registros congelados. Novas constantes 5 s e 0,5/1,0 R são decisões comportamentais explícitas; os campos RON modificados já constam no registro dimensional.

## Gates B2

Sete regressões Rust puras: ameaça estacionária/retirada e persistência, ponto de escape, limiares, quiet/energia, Rest chegada, preempção de caça e memória stale, exploração por visita. A suite B1 permanece.

39 casos real-motor (13×3 temperamentos). Roteiros e contratos:

| Caso | Exigência |
|---|---|
| lingering_cursor | Freeze inicial; nenhuma ação normal enquanto o estímulo permanece, inclusive após parar. |
| escape_vibration | Flee inicial; GoTo Run, ≥30 ticks Flee, pico ≥80 u/s e avanço ≥60 u durante Flee; nenhuma marcha contra a direção inicial. A vibração atrás é omnidirecional, não falsa visão traseira. |
| medium_cursor | Generic e Shy acionam Freeze reflexo; Bold não dispara reflexo e escolhe ação não defensiva. |
| quiet_hold | ≥590/600 ticks em Rest/Hold realmente parado; recuperação de energia. |
| rest_near | Rest Approach → ≥120 ticks Hold parado e energia final maior. |
| observe_remote | Observe, Face e Hold físico; estímulo sem projeção de investigação próxima. |
| moving_fly | Hunt inicial; uma captura válida e uma confirmação. Presa desloca 4 u/s. |
| airborne_fly / unreachable_fly / oversized_fly | Nenhum Hunt ou captura. |
| prey_and_threat | Ameaça preempta a caça; uma captura confirmada somente após remoção da ameaça. |
| groom | Groom inicial e ≥120 ticks Hold físico. |
| explore_T | Explore inicial, duas superfícies realmente visitadas, pelo menos uma transferência planejada. Janela minúscula é proibida em todos os casos. |

O probe grava CSV progressivamente (preserva prefixo se houver erro), log por execução e resumo; valida captura pela boca pré-tick, entidade presente, pousada, tamanho e ID. O verificador Python independente exige o conjunto exato de traces e ticks, margem ≥8 u, limite de velocidade, ausência de Blocked/clamps (clamps verificados pelo host/Rust), drives finitos, nenhuma alternância A-B-A não-reflexa dentro de 120 ticks, ack único, nenhuma queda de fome sem ack, contratos específicos. O SVG usa marca de repouso físico para distinguir Rest Approach de Rest Hold e marca captura. Os testes Python usam somente traces sintéticos, não certificam a física.

```bash
bash tools/run_brain_behavior_checks.sh
```

Roda todos os gates B1 e A0–A2.3 (incluindo regressões de escala/fuzz/corrida) + B2, salva `artifacts/stage4-b2-*`, inclusive falhas. `PASS_B2_BEHAVIOR_CANDIDATE_PENDING_ECOSYSTEM` significa todos os gates amostrados passaram; não conclui Estágio 4. A ausência de Rust neste ambiente impede executar a nova simulação ou fmt/Clippy/testes. O próximo checkpoint depende do Fedora; somente após aprovação entram o ecossistema autônomo, intercepção/fuga da presa, reentrada comportamental em mundo mutável, MotorModel calibrado, soaks e calibração etológica. Não alterar snapshot 3.1 sem aprovação explícita.
