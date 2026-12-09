# Estágio 3 — correções corrigido6

Esta revisão trata três causas-raiz identificadas nos artefatos Fedora 43 de 08/12/2026.

## 1. Fechamento incorreto de rotas em trilhos fechados

`follow_path` no sentido positivo excluía `s=0` ao atravessar a costura da polilinha. A rota pulava diretamente do último canto para a projeção inicial, criando uma diagonal que cortava o interior da tela/janela. Agora o vértice da costura é incluído antes de fechar o laço. Foi adicionada regressão que exige que todas as arestas sigam trechos visíveis.

## 2. Oscilação ao terminar um giro em vértice duro

O navegador respeitava `released_hard_vertex_s` apenas no cálculo de frenagem/curva, mas não no cálculo do alvo geral de giro. Como o corpo terminava o giro alguns pixels antes do vértice, o alvo continuava sendo o próprio canto de entrada; o controlador então girava de volta, alternando orientações e prolongando os giros. O filtro de vértice liberado agora também é usado pelo cálculo do alvo de giro. O vértice só deixa de ser liberado quando a projeção do corpo o ultrapassa.

## 3. Reentrada após oclusão parcial da janela de suporte

A lógica anterior podia tratar como suporte válido uma janela cujo ponto correspondente ao corpo já estava ocluído, porque `project_visible` retornava a ponta visível mais próxima (às vezes a poucos pixels). Agora a decisão usa `project_full` para localizar o ponto real do corpo na polilinha completa e exige que esse parâmetro específico continue visível, além de estar dentro de `attach_dist`. Se estiver encoberto, o navegador procura a projeção visível mais próxima excluindo o trilho que acabou de ficar oculto; isso evita escolher novamente a ponta de um intervalo interrompido e terminar bloqueado ali. A mesma verificação de visibilidade real é usada ao preservar o referencial anterior, impedindo que a etapa final restaure um suporte que já está oculto.

## Integridade e validação

- Nenhum arquivo em `crates/spider-core` foi alterado.
- `golden/stage2_hashes.txt` permanece intocado.
- A folga de 6 px e demais invariantes não foram relaxadas.
- Foram incluídos testes de regressão para a costura do laço, o vértice liberado e a reentrada após oclusão parcial.

Execute no Fedora 43 com Rust 1.100.1:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
env PROPTEST_CASES=10000 cargo test --workspace --locked
./tools/run_stage3_checks.sh
```

Este ambiente de preparação não contém `rustc`/`cargo` e não tem acesso à rede para instalar a toolchain. Portanto, as alterações foram aplicadas e revisadas estaticamente, mas precisam ser compiladas e validadas no Fedora 43 antes de serem consideradas aprovadas.
