# ES-R2: estabilidade estatística

Experimento offline; sem alterações em `gait.rs`, ações, recompensa, rede ou
certificados. `spider-train` permanece o executável R1 padrão; `spider-train-r2`
implementa R2, sem dependências novas. Não admite política no runtime.

- População 64, sigma 0,05, learning rate 0,01. Cada candidato roda as mesmas
  quatro sequências por geração, com novos comandos na próxima geração.
- Ruído gaussiano antitético por par; redução de ranks centrados em ordem fixa.
- Compara incumbente, atualização ES e melhor amostra na mesma bateria fixa
  de 32 episódios (separada das seeds de treino). Seleção lexicográfica: maior
  número de ticks vivos, então maior soma de recompensa. Empate mantém incumbente.
- Promoção exige >90% dos ticks vivos tanto na bateria fixa quanto em outra
  bateria de 32 episódios renovada por geração, por cinco gerações consecutivas.
  Um fracasso zera o contador. Atingir 100% encerra apenas a promoção.
- Validação é usada para seleção, portanto não é teste independente final.
  Avaliar em seeds externas, por exemplo `--seed 9876` e outra seed nova.
- Checkpoint R2 inclui o payload exato R1, seed, geração, hiperparâmetros,
  nível, streak e checksums. Commit e espécie/range são checados como no R1.
  `PATH.best-30.txt`, `PATH.best-40.txt` etc. preservam os campeões de cada
  nível. `PATH.best.txt` guarda o campeão do último nível efetivamente avaliado;
  `PATH.txt` é o estado de retomada (pode já ter avançado ao nível seguinte).
- `--warm-start` importa pesos R1 somente se melhorarem a bateria fixa de
  30%, sem herdar o currículo. Não sobrescreve o checkpoint R1.

## Rodar

```sh
cargo fmt --all
bash tools/run_spider_train_r2_checks.sh
cargo run --release --locked -p spider-train --bin spider-train-r2 -- \
  train --species phidippus_regius --seed 123 --ticks 1200 \
  --generations 300 --checkpoint artifacts/es-phidippus-r2.txt
```

O teste de 1200 ticks é uma escolha de duração (20 s), compatível com a
avaliação de 512 pares enviada. Use 600 se quiser comparar diretamente com o
orçamento original. `center_reward` é a soma dos episódios de seleção;
`mean_reward` é a média por episódio da população. `ticks/s` inclui o trabalho
real dos candidatos, validação e promoção, não o orçamento de episódios mortos.

```sh
target/release/spider-train-r2 train --species phidippus_regius --resume \
  --generations 300 --checkpoint artifacts/es-phidippus-r2.txt
target/release/spider-train-r2 eval --species phidippus_regius \
  --seed 9876 --episodes 128 --ticks 1200 --fraction 0.6 \
  --checkpoint artifacts/es-phidippus-r2.best.txt
```

Não comparar scores de níveis distintos como se tivessem a mesma dificuldade.
Todos os testes existentes permanecem, incluindo equivalência de hash da
política zero. O runner adicional verifica retomada exata e avaliação pareada.
