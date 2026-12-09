# Estágio 2 v2 — aprovado e congelado como base do Estágio 3

O usuário aprovou o fechamento do Estágio 2 v2 e autorizou o início do Estágio 3.

## Decisões aceitas

- `foot_lookahead=0.18 s` mantido como limitação conhecida de `generic`; a fórmula e o scheduler não foram alterados. Atraso médio de referência a 45 px/s ≈ +9,89 px, menor que `step_threshold=18 px`, mas acima da meta de calibração proposta ±4,5 px. O limite opcional de ±4,5 px não é invariante deste release.
- Geometria B aprovada: todos os ossos da espécie genérica usam `l1=90 px`, `l2=80 px`; alcance total permanece 170 px e o alcance mínimo geométrico é 10 px (+ EPS).
- O usuário informou execução real no Fedora Linux 43 com Rust 1.100.1: `fmt`, `clippy -D warnings` e `test` passaram antes das últimas alterações desta base; o usuário aprovou a revisão final Opção B e os snapshots de referência.

## Hashes de regressão congelados

Os cinco hashes oficiais estão em `golden/stage2_hashes.txt` e são verificados pelo teste de regressão Stage 3:

- `walk.straight=09aa1a7ad9377fe5`
- `walk.accelerate_stop=88147d0ba9779b53`
- `walk.circle=fc5f7ba85e67fbf8`
- `walk.spin=1775f6e2e2feed74`
- `walk.zigzag=b6fb9e641774913f`

Estes hashes são imutáveis para o trabalho do Estágio 3. Qualquer falha da regressão é reportada; não editar golden para passar.

## Contrato do Estágio 3

No núcleo `spider-core`, somente `crates/spider-core/src/gait.rs` pode mudar para `Simulation::apply_frame_delta` e testes correspondentes. A mecânica de marcha, o scheduler, os parâmetros e as fórmulas permanecem congelados. Módulos do mundo/navegação ficam isolados no crate `spider-world`.

## Observação sobre tag Git

O pacote de preparação não contém `.git`; a tag `estagio2-v2` precisa existir no clone Git do usuário. O script de validação não cria nem modifica tags automaticamente.
