# Revisão do log correto — Clippy e testes do Estágio 3

**Base:** `spider-estagio3-candidato-2026-12-08-corrigido2.zip` (a versão indicada pelo usuário como correta).

## Correções realizadas

### Clippy (`-D warnings`)

- Removidos `#[must_use]` redundantes em `Rect::inset` e `Rect::expanded`, que já retornam `Result`.
- Substituídas comparações manuais por `RangeInclusive::contains` na interseção de segmentos.
- Removidas duas referências redundantes em `attachment_nodes`.
- Criado o alias `NavPanel` para o tipo do array de callbacks dos gráficos.
- Movida `escape_xml` para antes do módulo de testes.
- Convertidas inicializações `Navigator::default()` seguidas de atribuições em inicializadores de struct.
- Nenhum lint foi suprimido com `allow`.

### Falhas de testes

- **`clipping_interval_stays_in_unit_range`:** a propriedade passa a validar os quatro limites do retângulo com a tolerância numérica já usada (`1e-8`), em vez de aceitar apenas os dois cantos `min` e `max` como exceções.
- **Oclusão de janelas:** `segment_rect_interior` não encolhe mais o retângulo por `1e-9`. Para um segmento paralelo a uma borda, exige que a coordenada constante esteja estritamente dentro do retângulo; no eixo variável, recorta pelos limites exatos. Isso remove a faixa residual que permanecia dentro da janela de z superior. A propriedade de oclusão continua usando `contains_strict`, sem aumentar a tolerância.
- **`generic_species_file_loads_and_calculates_expected_rmax`:** os hips externos `(90, ±42)` têm módulo exato `hypot(90, 42)`, portanto `R_max = hypot(90,42) + 90 + 80 = 269,3176721434811 px`. O valor exibido com uma casa decimal é `269,3 px`; a margem continua `ceil(R_max)+10 = 280 px`. O teste verifica o valor geométrico exato e a apresentação arredondada.
- **`window_resize.ron`:** `ActionFile.rect` é `Option<RectFile>`, então o fixture agora serializa `Some((...))`.
- **Convergência Pure Pursuit:** o giro geral calculava o erro usando um ponto a apenas `1 px` da projeção. Quando o corpo está deslocado lateralmente, esse ponto quase coincide com a projeção e sua direção não representa o alvo de seguimento. O controlador agora usa o mesmo lookahead `Ld` do Pure Pursuit, limitado ao próximo vértice duro, para decidir o giro inicial. O domínio e o critério de convergência do teste não foram reduzidos. A mensagem de falha agora registra pose, rumo, velocidade e caminho para diagnóstico.
- **Fuzz / `leg_clearance`:** a violação de `5,850 px` não foi ocultada nem teve seu limite relaxado. A mensagem agora inclui comando de navegação, velocidades, pose e caminho do tick para localizar a causa. Essa falha ainda precisa ser reexecutada e resolvida; não há aprovação presumida.

## Arquivos modificados

- `crates/spider-world/src/geometry.rs`
- `crates/spider-world/src/graph.rs`
- `crates/spider-world/src/navigation.rs`
- `crates/spider-world/src/render.rs`
- `crates/spider-world/src/scenario.rs`
- `crates/spider-world/src/world.rs`
- `scenarios/world/window_resize.ron`

Nenhum arquivo mecânico do Estágio 2 (`spider-core/src/gait.rs`, `leg.rs`, `body.rs`) foi alterado nesta correção. Os hashes congelados e snapshots não foram editados.

## Validação disponível nesta sessão

- O patch foi gerado contra a versão correta `corrigido2.zip` e passou em `patch --dry-run -p1`.
- A validação de aplicação foi feita sobre todos os sete arquivos.
- Esta sessão não tem `cargo`, `rustc` ou `rustfmt`; portanto `cargo fmt`, Clippy e testes não foram executados após as mudanças.

## Próxima validação obrigatória no Fedora

Na raiz de `projeto-estagio3`:

```bash
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
env PROPTEST_CASES=10000 cargo test
```

Primeiro revisar os testes `spider-world` que falharam no log anterior, sobretudo `pure_pursuit_converges_from_within_100px_and_under_90deg` e `fuzz_is_deterministic_for_ten_thousand_ticks`. A falha de clearance só estará corrigida quando a medição real for `>= 6 px` em todos os ticks, sem mudanças no limite.

**Status:** candidato corrigido para nova execução; Estágio 3 não certificado.
