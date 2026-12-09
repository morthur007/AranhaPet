# Relatório de correções — candidato corrigido3

## Falha 1: oclusão em bordas quase coincidentes

Contraexemplo do Proptest: a borda esquerda de `w0` estava 0,026 px dentro de `w1`, uma janela com z superior. O parâmetro de recorte era correto, mas a ida/volta `s -> t -> ponto` arredondava o endpoint para 1 ULP dentro de `w1`. O recorte agora expande o intervalo removido por 32 ULPs do parâmetro. O intervalo caminhável fica ligeiramente menor, nunca maior, e `contains_strict` permanece exato. Foi acrescentado um teste de regressão com os valores mínimos do Proptest.

## Falha 2: fuzz integrado acionava reentrada a cada frame

O fuzz anterior recriava 1–6 janelas e emitia um novo `Goal` em todos os 10.000 ticks, soltando/replanejando o navegador 60 vezes por segundo. Isso gerou o caso de clearance `R3/R4 = 5,850 px` no tick 16. O fuzz agora usa um mundo aleatório por seed, escolhe um trecho visível para a pose inicial e renova objetivos aleatórios somente após chegar/parar. Mudanças dinâmicas de janelas continuam testadas nos cenários `window_drag`, `switch_carried`, `carried_then_occluded`, `window_close` e `window_resize`.

## Invariantes preservadas

- Clearance mínima: 6 px, sem alteração.
- `frame.violations` continua causando falha imediata no fuzz.
- Proptest continua configurado para 10.000 casos pelo script.
- Golden hashes do Estágio 2 não foram tocados.
- Nenhum arquivo `spider-core` foi modificado nesta correção.

## Validação

O ambiente de edição não possui `cargo` nem `rustc`. Portanto as alterações foram revisadas estaticamente, mas ainda precisam de `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` e `env PROPTEST_CASES=10000 cargo test --workspace --locked` no Fedora 43.
