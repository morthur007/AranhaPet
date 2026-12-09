# Estágio 2.1 — giro estacionário experimental

Baseline: Estágio 2 v2; manter `golden/stage2_hashes.txt`, `species/generic.ron` e a chamada legada `Simulation::step`.

## Evidência anterior

Varredura Fedora no commit `095ac9099a5f6e3495666f36ba0fdff9e44c1437`: 1080 casos. Em repouso, a 0,12 rad/s, generic CW/CCW = 9,701242/5,483717 px; generic_swapped = 5,483717/9,701242 px. Em CCW, wide10 e wide20 atingiram 6,907496 e 6,912784 px. A inversão do grupo inverte a assimetria; o espaçamento melhora a margem, mas não demonstra segurança após frenagem. A tabela anterior da generic limita o giro estacionário a 0,01 rad/s. Os CSVs brutos permanecem nos artefatos Fedora.

## Hipóteses e contrato

- Corpo parado não implica pés em home ou swing concluído.
- Preparação: comandar (0,0) pelo integrador existente até todas as patas em stance e erro máximo de home <= settle_threshold. Sem mover pés diretamente.
- Preferência experimental de grupo apenas no primeiro swing do giro, respeitando os gatilhos, cooldown e quatro apoios. A associação de grupo e sentido vem de dados do experimento.
- Comparar os mesmos estados pós-frenagem: legado, estabilizado, estabilizado com preferência. Não confundir seleção retrospectiva de simulações independentes com uma política online certificada.
- 6 px é invariante; 8 px é margem de certificação. Nenhum golden será atualizado.
- Não adotar automaticamente limites nem ativar a experiência no navegador. Não implementar alvo de swing rotacional novo sem medir as ablações e aprovar a matemática.

A preparação reutiliza a lógica de recenter já presente na marcha. A intervenção está explicitamente limitada a Stage 2.1; o contrato do Stage 3 em CLAUDE.md continua valendo para o navegador.
