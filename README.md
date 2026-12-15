# Spider — Estágios 1, 2 v2 e 3

Workspace Rust 1.100.1 para cinemática de uma aranha de oito patas, marcha tetrápode e mundo com trilhos/navegação.

## Build e checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
PROPTEST_CASES=10000 cargo test --workspace --locked
```

## Estágio 3

```bash
cargo run --locked -p spider-runtime -- maps layouts/world --species species/generic.ron --out out/world-maps
cargo run --locked -p spider-runtime -- suite scenarios/world --species species/generic.ron --out out/stage3 --fuzz-ticks 10000 --seeds 1,1592598566,464367618
```

Em Fedora/Linux, o script `tools/run_stage3_checks.sh` executa os checks, cenários, fuzz e renderizações, separando logs de artefatos.

Leia `docs/ESTAGIO3.md` para arquitetura, invariantes, cenários e a limitação do modelo axis-aligned.

**Validação:** este pacote foi preparado em um ambiente sem Rust instalado. Portanto, não afirma que a compilação/testes passaram; execute o script acima no Fedora 43 e examine `summary.txt` e os logs.


## Última correção — candidato corrigido5

Consulte [`CANDIDATO_CORRIGIDO5.md`](CANDIDATO_CORRIGIDO5.md), [`docs/RELATORIO_CORRECOES_CANDIDATO5.md`](docs/RELATORIO_CORRECOES_CANDIDATO5.md) e [`docs/APLICAR_CANDIDATO5_FEDORA43.md`](docs/APLICAR_CANDIDATO5_FEDORA43.md). O pacote ainda precisa ser compilado e executado no Fedora 43.

## Estágio 4

Execute `bash tools/run_stage4_checks.sh` para validar o runtime canônico e medir o primeiro degrau da corrida. O estado do gate e o contrato da fachada estão em [docs/ESTAGIO4.md](docs/ESTAGIO4.md).

## AranhaPet — vida contínua

```sh
cargo run --locked --release -p spider-bridge --example procedural_life -- out/vida 120 --replay
```

O modo procedural simula as três espécies, registra refeições e mortes,
e salva a experiência de cada indivíduo. As opções de escassez, a
retomada de uma sessão e o runner de replays estão em
[docs/INTERVENCAO_4_5.md](docs/INTERVENCAO_4_5.md).
