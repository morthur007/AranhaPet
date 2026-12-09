# Correção dos erros reportados em `cargo clippy` / `cargo test`

Data: 2026-12-08

## Alterações

1. `crates/spider-world/src/scenario.rs`
   - `LegConfig` não é exportado por `spider_core::gait`.
   - Importado do caminho público `spider_core::LegConfig`, que é reexportado em `crates/spider-core/src/lib.rs`.

2. `crates/spider-world/src/graph.rs`
   - Adicionado `use proptest::prelude::*;` ao módulo de testes.
   - Isso coloca `any::<u64>()` e `prop_assert!` no escopo do teste de propriedade A* vs. Dijkstra.
   - Removidos parênteses redundantes em volta do cast usado para a coordenada Y, eliminando `clippy::unused_parens` sob `-D warnings`.

3. `crates/spider-world/src/world.rs`
   - Adicionado `use proptest::prelude::*;` ao módulo de testes, disponibilizando `prop_assert!` nos testes de propriedade de arco e oclusão.

## Escopo

As mudanças são restritas a imports de compilação/teste e a uma expressão equivalente sem parênteses redundantes. Não alteram algoritmos, limites, tolerâncias, snapshots, hashes congelados, parâmetros de marcha ou geometria.

## Verificação

A versão foi inspecionada estaticamente e o pacote ZIP foi validado. Não foi possível executar `cargo fmt`, `cargo clippy` ou `cargo test` neste ambiente, pois `cargo`, `rustc` e `rustfmt` não estão instalados. Portanto, esta correção ainda precisa ser validada na toolchain local do projeto.
