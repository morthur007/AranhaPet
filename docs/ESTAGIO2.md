# Estágio 2 — corpo e marcha

## O que foi entregue

- Corpo de monociclo com aceleração longitudinal limitada, velocidade angular limitada e atualização determinística por `dt`.
- Oito patas com quadril e posição `home` no referencial do corpo, pé em mundo e IK de dois ossos reaproveitado do estágio 1.
- Estados `Stance` e `Swing`; âncora de stance imutável, trajetória XY por smoothstep e altura gráfica parabólica.
- Marcha tetrápode dirigida pelos dados da espécie. A espécie `generic` configura os grupos `A = [L1, R2, L3, R4]` e `B = [R1, L2, R3, L4]`.
- Alvo preditivo, limite de alcance interno/externo, duração de swing limitada pela velocidade, recentralização quando parado e cooldown de transição.
- Verificações de apoio, alcance, velocidade do pé, imobilidade em stance, correspondência da ponta IK com a âncora, ausência de cruzamento e folga mínima de 6 px entre segmentos de patas vizinhas.
- Hash FNV-1a da trajetória e testes de determinismo.
- Renderização SVG e PNG: linha do tempo, rastro de pegadas e tira de seis posturas. Violações aparecem em vermelho e são registradas com tick no relatório.

## Estrutura

- `crates/spider-core/src/body.rs`: corpo e cinemática de monociclo.
- `crates/spider-core/src/leg.rs`: configuração, estado e IK por pata.
- `crates/spider-core/src/gait.rs`: grupos, controlador, execução e hash.
- `crates/spider-core/src/geometry.rs`: fecho convexo, ponto-em-polígono e interseção inclusiva.
- `crates/spider-core/src/invariants.rs`: verificações compartilhadas.
- `crates/spider-render/src/walk.rs`: leitura dos RON e relatórios visuais.
- `species/generic.ron`: dados da espécie de referência.
- `scenarios/walk/*.ron`: reta, aceleração/parada, círculo, giro no lugar e zigue-zague.

## Executar

Use a versão definida em `rust-toolchain.toml` (Rust 1.100.1):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Gerar os relatórios de todos os cenários:

```bash
for scenario in scenarios/walk/*.ron; do
  name=$(basename "$scenario" .ron)
  cargo run -p spider-render -- walk "$scenario" --out "out/walk/$name"
done
```

Cada diretório recebe `*_gait_timeline.svg`, `*_trail.svg`, `*_frame_strip.svg` e `*_report.txt`; com a feature `png` padrão, também são gravadas versões PNG.

## Convenções e limitações

As fórmulas e a ordem de atualização estão em `SPEC.md`; as escolhas de geometria e invariantes estão em `DECISIONS.md`. A espécie de referência usa quadris dianteiros em `x = +90 px` e traseiros em `x = -90 px`, dentro do contorno do corpo. A verificação de folga mínima (6 px) é mais forte que a verificação de cruzamento: toque, sobreposição e proximidade excessiva também são reportados.

O estágio não implementa aderência a superfícies, cérebro, teia ou dinâmica física 3D; esses itens permanecem fora do escopo definido para esta etapa. GIF/APNG é opcional e não faz parte do caminho obrigatório.


## Correções de revisão

- Tira de quadros: `viewBox` adaptativo calculado a partir dos quadris, joelhos, pés, hull de apoio e contorno do corpo; teste verifica todos os pontos incluídos.
- Fase: removido `phase_offset`. O campo `group` define associação. `φ_medida` é calculada pelos ticks reais dos inícios de swing, usando o primeiro ciclo completo do grupo de referência; o teste A/B exige defasagem entre 0,35 e 0,65. A medição não altera o agendamento.
  - Localização anterior: `phase_offset` era membro de `LegConfig` em `crates/spider-core/src/leg.rs` e era lido por `Simulation::new()` em `crates/spider-core/src/gait.rs` para compor a ordem inicial. Agora a ordem usa `gait.groups`; a variável interna é `group_order`.
- Lookahead: a fórmula `end = home_world + vel_world * foot_lookahead` permanece intacta e o parâmetro continua em segundos. Por decisão desta revisão, `generic.ron` mantém `foot_lookahead: 0.18`. A fase medida passa nos cinco cenários. A 45 px/s, o atraso médio é aproximadamente +9,89 px: excede a meta de calibração proposta de ±4,5 px, mas fica abaixo do `step_threshold` de 18 px. A banda de ±4,5 px é uma meta de qualidade, não uma invariante rígida. A possível regra de separação mínima entre partidas dos grupos fica para polimento futuro; o scheduler e a fórmula não foram alterados.
- Geometria: envelope retangular de corpo 220×100 px; quadris traseiros em x=-90 (dianteiros x=+90); `generic` usa `l1=90 px` e `l2=80 px`, mantendo alcance máximo de 170 px e `R_max`, mas introduzindo alcance mínimo geométrico de 10 px (+ `EPS`). A referência Python mediu folga mínima de 9,701242 px no giro e pelo menos 10,417165 px nos outros cenários; a invariante rígida continua em 6 px.
- Rastro: área SVG ampliada, escala X/Y em pixels, símbolos separados para posição inicial e touchdown. O estado sem swing é rotulado como “apoio total”.
- Contact sheet: `walk-sheet` reúne tira de seis posturas dos cinco cenários de marcha.
- Bend: `bend` uniforme em cada lado; todas as patas L usam `Left`, todas as R usam `Right`.
- Teste de enquadramento: percorre todos os frames dos cinco cenários e garante que quadris, joelhos, pés, contorno e ponta do vetor de heading estejam dentro do `viewBox`.
- Varredura lookahead: `out/reference/foot_lookahead_sweep.md`, `out/reference/foot_lookahead_sweep.csv`, `out/reference/foot_lookahead_calibration.csv` e `out/reference/foot_lookahead_candidate_050.csv`. O valor de 0,18 s foi mantido conscientemente; 0,50 s não foi adotado porque falha a fase em reta e aceleração/parada.
- Validação de referência: cinco cenários, fuzz PCG32 de 10.000 ticks executado duas vezes e hash reproduzível em `out/reference/fuzz_determinism.txt`. Esses artefatos vêm de um harness Python independente e não substituem `cargo test`.

## Fechamento v2 — estado da revisão

- `GaitConfig.lookahead` foi renomeado para `GaitConfig.foot_lookahead`; o leitor RON e os testes usam o mesmo nome.
- A decisão de calibração mantém `foot_lookahead: 0.18` como limitação conhecida, sem alterar a fórmula ou o scheduler.
- A geometria B (`l1=90`, `l2=80`) foi aplicada à espécie e ao helper dos testes; o teste novo cobre alcance mínimo de 10 px.
- Relatórios Rust `*_report.txt` passaram a incluir fase A/B e folga mínima, com tick, par e segmentos. O coletor cria `scenario-summary.csv` a partir desses relatórios Rust.
- O script registra o comando literal `PROPTEST_CASES=10000 cargo test --workspace --locked`.
- A validação Rust feita pelo usuário antes desta alteração geométrica foi relatada como aprovada. A alteração 90/80 exige nova execução completa no Fedora antes do congelamento.
- Ainda não foram criados `golden/stage2_hashes.txt` nem a tag `estagio2-v2`; ambos aguardam nova execução Rust e reaprovação visual do usuário.

## Revisão de fechamento v2 — decisões aplicadas

- `foot_lookahead=0.18 s` permanece em `species/generic.ron`. A limitação de atraso está documentada: na referência independente, a 45 px/s é aproximadamente +9,89 px, abaixo do limiar de passo de 18 px, embora fora da meta opcional de ±4,5 px. A fase medida permanece no intervalo de revisão dos cinco cenários. Nenhuma mudança foi feita na fórmula ou no scheduler.
- Geometria B aplicada: cada pata usa `l1=90 px`, `l2=80 px`; alcance máximo 170 px, mínimo geométrico 10 px (+ EPS). Teste novo cobre a condição mínima.
- O relatório individual da renderização Rust passa a incluir fase medida A/B e folga mínima entre segmentos vizinhos. A execução deve ser repetida na toolchain Rust do usuário antes da aprovação final.
- O script imprime no log o comando exato `PROPTEST_CASES=10000 cargo test --workspace --locked`.
- Contact sheet e imagens de referência foram regeneradas para a geometria B. Não criar/atualizar goldens nem tag `estagio2-v2` até reexecução Rust e aprovação visual do usuário.
