# ES-R5 — currículo multienvelope (experimental)

Base: `acda9c6c715bba8942529c2e5e538cd9195691fe` (R4 congelado). O treinador R4 e seus checkpoints permanecem intactos. Não se trata de admissão runtime.

## Ambiente e migração

- Rede 196–32–34. Os 160 pesos de entrada antigos por neurônio, os vieses e a camada de saída são preservados; 36 novas colunas iniciam em zero. A aritmética da soma antiga é mantida. O teste de migração compara bits de ações e o rollout antigo sem suspensão.
- A normalização original de velocidade e yaw não é alterada. A fronteira é expressa em BL/s e como fração do certificado. Phidippus: 0,90 a 3,40 em dez incrementos de 0,25; outras espécies: dez incrementos entre a referência R4 e o Run congelado. É necessário checkpoint R4 com currículo 100, da própria espécie.
- Nível inicial: marcha e comandos aleatórios R4 a 60 Hz; suspensão desligada preserva o ambiente original. Níveis seguintes: preset Run `species/gaits/a6-r3`, planejador longitudinal existente, janelas calculadas para a velocidade do nível, parâmetros de cadência, alcance, curvas, perfil de taxas e relógio do certificado (120/240 Hz). A reconstrução do endpoint exige os mesmos curso, ciclo, duty factor e offsets registrados. As âncoras, cápsulas, limites articulares, alcance, velocidades e COM são auditados por tick. A suspensão A6 é a resposta de primeira ordem já usada no probe, não física de força completa.
- Os níveis superiores são retos, sustentados no cap; metade dos episódios, em expectativa, inclui uma parada/repartida com instante sorteado. A7 não foi certificada; não se extrapola velocidade de curva. As entradas de carga são participação uniforme entre apoios (proxy, não forças físicas). O R5 ainda não porta o governador transacional A6, as previsões completas de swing/Stop, nem a interpolação dos presets Creep/Walk/Run em movimento. A5/R3 é semente de configuração, não certificado do rollout novo. Os 0,9 BL/s antigos são retidos como estrato R4; a marcha A5 nos níveis superiores é uma nova distribuição.

## Otimização

- Um único comando, warm-start do campeão R4. 50% dos episódios de treino na fronteira, 50% sorteados entre níveis anteriores (no primeiro nível, todos nele), pares com e sem suspensão compartilham a mesma seed. Todos os candidatos recebem a mesma mistura. Tempo de episódio em segundos físicos, não número de ticks.
- ES antitético multiescala, centro exploratório separado, oito finalistas por padrão. População, seleção, confirmação, arquivo e holdout distribuem episódios pelas threads disponíveis. Redução ordenada por índice; `SPIDER_TRAIN_THREADS` limita os workers.
- Validação estratificada com cobertura de todos os níveis × ambas fidelidades. Comparação lexicográfica: mínimo de sobrevivência por célula, média das células, recompensa média normalizada por duração. Substituição somente por melhora pareada em seleção e confirmação renovadas, sem regressão na bateria fixa de arquivo. Holdout novo não participa da seleção.
- Promoção exige todas as células >= 95% de sobrevivência, incluindo seleção, confirmação, arquivo e holdout, por três gerações consecutivas do mesmo campeão. Em alta velocidade, adicionalmente >=90% dos ticks planejados de regime atingem >=95% da velocidade solicitada; ticks perdidos por falha contam como não atingidos. Sem promoção forçada. Fim automático no alvo, orçamento ou estagnação. O estado completo é salvo a cada geração e um checkpoint separado é mantido por fronteira, inclusive antes de promovê-la. Pontuações entre fronteiras diferentes não são comparáveis.
- O custo cresce com as células adquiridas; o paralelismo não elimina o custo da validação. Por padrão 32 candidatos, 16 episódios por candidato, 8 por célula em cada bateria, 20 s. Reduzir para testes não equivale a certificação.

## Operação

```
cargo fmt --all
bash tools/run_spider_train_r5_checks.sh artifacts/es-phidippus-r4.best-100.txt
cargo build --release --locked -p spider-train --bin spider-train-r5
old=artifacts/es-phidippus-r4.best-100.txt
source_commit=$(sed -n 's/^commit=//p' "$old" | head -n 1)
SPIDER_TRAIN_THREADS=20 target/release/spider-train-r5 train \
  --species phidippus_regius --warm-start "$old" --source-commit "$source_commit" \
  --curriculum auto --target a5 --fidelity mixed --promotion-threshold 0.95 \
  --promotion-streak 3 --generations 500 --checkpoint artifacts/es-phidippus-r5.txt \
  | tee artifacts/train-phidippus-r5.tsv
```

Retomar com `train --resume --species phidippus_regius --checkpoint ... --generations 500`. Se o HEAD mudou, fornecer `--source-commit` extraído do checkpoint R5. O comando `eval` usa seeds independentes e compara zero residual com o campeão por todas as células até a fronteira armazenada. `trace` registra a pose real e os segmentos e contatos 3D de um episódio escolhido; o formato adiciona linha `B` ao trace R4 para altura/pitch/roll e comandos, portanto não se afirma que o HTML R4 interprete a pose corporal corretamente. As linhas `cell` do log registram velocidade solicitada em BL/s, fração A5, sobrevivência, velocidade atingida, média e pico reais; `generation` registra os resumos e violações do holdout.

## Validação

O patch não altera nenhum preset. Não introduz dependências nem altera o Cargo.lock. Inclui testes de migração, rollout legado, mistura, maximin e redução paralela; o runner inclui reconstrução dos três presets, compilação e comparação de checkpoints 1/4 threads usando o R4 fornecido. Compilação e resultados físicos são pendentes do toolchain Fedora. Os valores de taxa certificados são usados somente no R5 de alta velocidade, sem modificar limites de geometria.
