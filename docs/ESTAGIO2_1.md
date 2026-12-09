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

## Execução

```bash
cargo fmt --all
bash tools/run_stage21_checks.sh 10
```

A primeira rodada usa 60, 70, ..., 180 ticks de aproximação, quatro velocidades (15/25/35/45 px/s), repouso, nove taxas angulares nos dois sentidos e três intervenções: 2.862 casos. Use stride 30 para uma sondagem mais curta (1.134 casos), ou stride 1 para cobertura de todos os ticks dessa janela (26.190 casos). A janela é finita: não equivale a provar cobertura de todo estado da marcha.

O prefixo de aproximação/frenagem é clonado para as três intervenções. A preparação usa a marcha legada, e o giro termina após 180°, seguido de recuperação até postura home. O tempo de giro inclui a preparação, mas não a aproximação nem a recuperação; os três tempos em ticks são relatados separadamente. Erros de execução são registrados como casos falhos. A preferência é consumida pelo chamador assim que o primeiro grupo entra em swing; se outro grupo entrar por necessidade/cooldown, o caso não certifica a política de preferência.

Saídas: `turn_probe.csv`, `turn_candidates.csv`, `turn_paired.csv`, `turn_report.md`, logs e relatórios visuais representativos. O `status` do script mede a execução, não a certificação de uma taxa. Violações físicas em ensaios exploratórios não são ocultadas nem significam que a infraestrutura falhou.

## Critério de avanço

Avaliar a margem mínima de 8 px em todos os casos da grade, inclusive preparação e recuperação, e verificar se o grupo escolhido foi realmente o solicitado. Se o candidato de 0,20 rad/s nos dois sentidos passar, ampliar a cobertura para diferentes fases, reversão, giros interrompidos e retomada de caminhada. Só depois integrar ao navegador de forma opt-in. Caso falhe, analisar tick/par e decidir se é necessário propor o alvo de swing rotacional em um commit futuro. Não copiar automaticamente resultados para `species/yaw`.
