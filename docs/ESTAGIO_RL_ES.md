# RL residual — experimento ES isolado

Não integra a política ao runtime e não altera os RON, a A5/A6/A7, limites ou hashes golden. A baseline deste primeiro ensaio é o scheduler nativo de 60 Hz com o rig anatômico de cada espécie (BL=164 u), gait e pares planares do template genérico, aceleração/frenagem do perfil funcional. Não é a marcha de Run certificada a 120/240 Hz da A5. O teto padrão é o Run do perfil funcional; `--v-max-bl` permite estudar outros alvos, sem promover uma certificação. A velocidade angular máxima da sequência vem do perfil funcional de guinada em movimento.

A reserva usa `ReachModel::nominal_margin` (margem interna/externa da cadeia anatômica a altura neutra), com a altura do swing. Toda violação do FrameReport encerra o episódio. Isto não substitui a auditoria 3D de cápsulas/COM nem a previsão de Stop A6; o aprendizado inicial é deliberadamente limitado ao núcleo e à margem de alcance. Nenhuma política é autorizada para runtime por este teste.

Observação: 48 escalares (6 por pata na ordem estável do rig) + 8 globais. x/y e margem divididos por BL, apoio e progresso em [0,1], idade em segundos/3 com saturação. v/omega, comandos e diferenças normalizados pelos respectivos tetos. Os dois últimos valores são +1 para grupo ativo, -1 para candidato quando nenhum ativo, 0 para os demais. Os 17 outputs tanh representam quatro conjuntos (dx,dy,duração,altura) por tetrada candidata, na ordem estável do rig, e early start (positivo solicita). Escalas ±0,05 BL, ±0,05 s, ±0,025 BL. O offset local é convertido a coordenadas mundiais; o core ainda valida todos os limites. Se não há lançamento, a proposta expira; nunca modifica swing ativo ou âncora. Rede 56→32→17, tanh, última camada zero e viés early fixo -2 (tanh ≈ -0,964) mais viés treinável.

Comandos de 30..180 ticks, PRNG SplitMix64. Fração inicial 30%, incrementos de 10% até 100% quando a política central atualizada supera 90% de ticks vivos em quatro episódios separados. Recompensa 0 no tick de falha, nos vivos `1 - abs(v-v_cmd)/v_ref - abs(omega-omega_cmd)/omega_ref`. Sobrevivência = ticks vivos / orçamento total. A duração e sequência da avaliação são congeladas por seed, independentes da política.

OpenAI-ES: população par, ruído gaussiano antitético, uma scoped thread por candidato, mesma seed de comandos por par, ranking centrado com empates pela média das posições, redução fixa pelo índice, passo `lr/(N*sigma) * sum((utility_plus-utility_minus)*epsilon)`. Sem relógio, hash map ou RNG compartilhado na otimização. Checkpoint texto hexadecimal IEEE-754 (exato), estado completo de seed/geração/currículo/hiperparâmetros, espécie, tetos, commit Git e FNV-1a de integridade (não criptográfico). Reprodutibilidade bit a bit no mesmo binário/arquitetura, não promessa entre diferentes libm/compiladores. Commit identifica HEAD, não alterações locais: faça commit antes de treinar se precisar de proveniência exata.

```
cargo fmt --all
bash tools/run_spider_train_checks.sh
cargo run --release --locked -p spider-train -- train --species phidippus_regius --population 32 --sigma 0.2 --seed 123 --generations 100 --checkpoint artifacts/es-phidippus.txt
cargo run --release --locked -p spider-train -- train --species phidippus_regius --resume --generations 100 --checkpoint artifacts/es-phidippus.txt
cargo run --release --locked -p spider-train -- eval --species phidippus_regius --seed 9876 --episodes 32 --checkpoint artifacts/es-phidippus.txt
cargo run --release --locked -p spider-train -- bench --species all --ticks 100000
```

Bench usa uma thread, sem rede ou ES, inclui reset de episódios terminados, conta ticks efetivamente tentados, não extrapola. A saída contém apenas espécie e ticks/s. O runner conserva logs de benchmark, eval, regressão e Clippy, sem editar goldens.
