# ES-R3: auditoria e exploração

Experimento isolado, sem alterar o núcleo, A5/A6/A7, ações, observações, recompensa ou limites. R1/R2 permanecem disponíveis.

## Auditoria antes de treinar

`bash tools/run_spider_train_audit.sh artifacts/es-phidippus-r2.best-50.txt phidippus_regius`

Se o checkpoint foi gravado em outro commit, informe como terceiro argumento o SHA exato armazenado em `commit=` no checkpoint. A importação é explícita, verifica os checksums e espécie/faixa de comando; não é certificação de compatibilidade entre versões do simulador. Para reproduzir o treinamento original, use a revisão original do ambiente. O runner usa seed 54321, quatro níveis e 128 episódios pareados por nível. Oito replays diagnósticos por nível são escolhidos por melhoria, regressão, empate com falha e conclusão de ambos, alternando categorias. A seleção não representa a distribuição estatística. `episodes.tsv` contém a amostra inteira. `--episode-seed` no binário reproduz a seed direta exibida por eval, não uma seed-base.

O trace usa o FrameReport da transição real, inclusive violações e detalhes originais, não um FrameReport refeito depois do erro. `A/R/T` são propostas antes do tick, em coordenadas locais e unidades do ambiente; não implicam que o scheduler tenha consumido os resíduos. `L` registra pose planar, margem radial nominal, alvo de swing, duração, altura, progresso e contador de transições. `G` registra as quatro distâncias de segmentos para cada par vizinho que o núcleo verifica. `E` registra o erro do scheduler sem fabricar frame. `X/S` são o desfecho. Comparação automática de todos os outcomes/hash selecionados com o rollout sem instrumentação. Replays HTML são gerados offline por Python stdlib, um por seed, com corpo desenhado de forma esquemática, mesma escala BL, comandos, suporte, ação e falhas. Não são visualizações anatômicas 3D, nem previsão de Stop. Nenhuma tolerância relaxada.

## Treinamento

`target/release/spider-train-r3 train --species phidippus_regius --warm-start artifacts/es-phidippus-r2.best-50.txt --level 50 --checkpoint artifacts/es-phidippus-r3.txt --generations 300`

Configuração padrão 64 candidatos, 16 episódios de busca compartilhados, 8 finalistas amostrados e 3 propostas ES com learning rate multiplicado por 0.25/1/2. Antitético em três escalas de sigma, começando em 0.01/0.05/0.10, limitado a [0.005,0.1]. Gradiente centrado em ranks de recompensa e dividido pelo sigma de cada par; não é CMA-ES. A cada 5 tentativas sem novo campeão aumenta sigma; após 25 reinicia o centro no campeão com sigma reduzido. Centro exploratório pode avançar sem substituir campeão. Todos os finalistas, centro e campeão são avaliados na mesma bateria de 32 (8 âncoras fixas, 24 renovadas). A melhor proposta só substitui o campeão quando melhora também em 32 sequências adicionais pareadas; sobrevivência tem prioridade e recompensa desempata. Promoção exige >90% em seleção, confirmação e terceiro conjunto renovado, por 5 gerações consecutivas do mesmo campeão. As métricas de seleção variam com o conjunto de seeds, não são um recorde monotônico. Checkpoint preserva centro, campeão, sigma, estagnação, streak, seed e configuração. Campeões individuais são guardados; `.best.txt` e `.best-50.txt` são checkpoints V1 de pesos avaliados, compatíveis com `spider-train-r2 eval` no mesmo commit. R3 `--resume` usa o checkpoint completo, não os arquivos best. Não reinicia nem sobrescreve R2. A semente de auditoria externa não entra no treinamento. Use ainda sementes novas para a avaliação final, pois inspeção repetida da auditoria também pode influenciar escolhas humanas.

## Gates

`cargo fmt --all` e `bash tools/run_spider_train_r3_checks.sh`. Testes audit/hash, determinismo e retomada exata, regressões do núcleo e Clippy. O runner não altera snapshots. Os resultados de treinamento não garantem desempenho A5 ou certificação 3D.
