# Estágio 3 — candidato corrigido5

## Origem

Revisão baseada na execução Fedora 43 enviada pelo usuário. Na execução anterior:

- `fmt` e Clippy haviam passado;
- os testes `spider-core` e `spider-render` passaram;
- 52/54 testes de `spider-world` passaram;
- falharam `graph_creates_four_shared_nodes_for_crossing_window_edges` e `fuzz_is_deterministic_for_ten_thousand_ticks`.

## Correção 1 — cruzamento nos limites de oclusão

A visibilidade dos trilhos é deliberadamente recuada por um guard espacial para impedir que arredondamentos reabram uma faixa dentro de uma janela de z superior. O grafo, porém, descartava também a própria interseção geométrica na borda da janela superior, impedindo a criação dos nós compartilhados de um cruzamento.

A correção:

1. aceita uma interseção que coincide com a borda de uma janela que oclui aquele trilho;
2. só ancora o parâmetro `s` no endpoint visível mais próximo quando a distância está dentro do guard numérico do recorte;
3. mantém o ponto geométrico exato da interseção para os dois trilhos;
4. atualiza o candidato de endpoint já existente, evitando nó duplicado e aresta artificial de comprimento zero;
5. mantém a tolerância global de união de pontos e a regressão que impede unir os extremos de uma lacuna física de `5e-10 px`.

O interior da janela superior continua oculto e sem aresta navegável.

## Correção 2 — orientação inicial do fuzz

O fuzz escolhia o ponto inicial em um trilho visível e inicializava o corpo com o tangente positivo do trilho. O A* podia escolher a rota no sentido oposto, criando um giro inicial desnecessário de 180 graus. No teste reportado, isso levou a uma folga momentânea de `5.964 px` entre L3/L4 durante `Turning`.

Agora o fuzz planeja a rota antes de instanciar a simulação e inicializa o heading alinhado com a primeira aresta real do caminho. O fallback continua sendo o tangente do trilho se o caminho não tiver segmento utilizável.

Essa alteração não relaxa nem remove a invariante de `6 px`, não modifica a marcha e não altera os comandos da simulação depois de criada. As verificações de convergência com poses iniciais deslocadas e erro de rumo inferior a 90 graus continuam separadas nos testes de navegação.

## Novos testes

- `intersection_at_occlusion_boundary_is_shared_but_hidden_interior_is_not`;
- `fuzz_initial_heading_follows_the_first_planned_route_edge`;
- a regressão de lacuna física permanece exercitada em coordenadas grandes, para assegurar que a tolerância ULP não funda nós separados por `5e-10 px`.

## Integridade do Estágio 2

- Nenhum arquivo de `crates/spider-core` foi modificado.
- `golden/stage2_hashes.txt` foi mantido byte a byte.
- Não foram regenerados hashes dourados nem criada tag nova.

## Validação pendente

Este ambiente de preparação não tem `cargo`, `rustc` ou `rustfmt`. Portanto, este pacote é um candidato de correção estática, ainda não compilado aqui. A aceitação depende da execução real no Fedora 43:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
env PROPTEST_CASES=10000 cargo test --workspace --locked
./tools/run_stage3_checks.sh
```

Resultado esperado: todos os testes verdes e a suíte integrada sem violações. Se a folga mínima ainda ficar abaixo de 6 px, a falha deve ser investigada — não se deve alterar a tolerância.
