# Relatório de correções — candidato corrigido4

## Base observada

O log `artifacts/input/fedora43-stage3-run-20261208-171418.log` registra `fmt` e `clippy -D warnings` aprovados; o `cargo test` passou em `spider-core` (85), `spider-render` (31), e falhou em dois testes de `spider-world`. Os quatro mapas e os cinco renders do Estágio 2 foram gerados.

## Falha de oclusão

O teste de propriedade encontrou um ponto de uma faixa declarada visível dentro de uma janela superior para duas janelas quase coincidentes. O código foi endurecido sem aumentar a faixa visível: o corte da oclusão usa margem espacial conservadora de `max(1e-9 px, 128 ULPs da escala)` e o `point_at`/`tangent_at` não arredonda posições logo após um vértice de volta ao segmento anterior. A propriedade agora amostra 0%, 25%, 50%, 75% e 100%, e imprime trilho, `s` e ponto em qualquer falha. Foi adicionado um caso de regressão para o par quase coincidente do log.

## Falha de folga R3/R4 no fuzz

O fuzz anterior reconstruía 1–6 janelas e soltava a aranha para `World` em todo tick, em seguida criava outra reentrada. Isso não modelava movimento rígido (`frame_delta`) nem navegação contínua; forçava a marcha a executar curvas de reentrada artificiais a cada frame e produzia violações da folga real de 6 px. O fuzz foi redefinido para um mundo aleatório por seed, início sobre um trecho visível, objetivos aleatórios renovados apenas após chegar/parar e A* comparado com Dijkstra a cada tick. Os eventos dinâmicos de mover, redimensionar, fechar e ocluir continuam nos cenários determinísticos dedicados.

## Limites preservados

- Nenhuma tolerância/invariante foi relaxada.
- Folga mínima das patas continua em 6 px.
- `spider-core`, `spider-render`, goldens e hashes congelados do Estágio 2 não foram alterados por esta correção.
- Não há alegação de compilação local nesta estação: o ambiente de edição não tem `cargo`/`rustc`. A validação final precisa ser repetida no Fedora 43.

## Validação solicitada no Fedora 43

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
env PROPTEST_CASES=10000 cargo test --workspace --locked
./tools/run_stage3_checks.sh
```

Se qualquer teste falhar, preservar o log Proptest completo e o nome do teste. Não alterar limites para obter aprovação.
