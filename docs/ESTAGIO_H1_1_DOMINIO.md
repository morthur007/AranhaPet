# H1.1 — domínio contínuo

Base: stage24-skills, a8eefef905c722edbd12ea5f2ae8f1b796212d8f (B4a-R).
Esta intervenção é aditiva; não altera o runtime legado nem ativa um novo
runtime. Nenhuma janela, trilho sintético, grafo ou transferência de suporte
é necessária para construir `ContinuousWorld`.

- `spider_world::continuous::ScreenEnvelope` recebe alcance planar real,
  extensão do envelope corporal e reserva explícita em unidades canônicas.
- `ContinuousWorld` separa o domínio físico do inset conservador do centro.
  Mantém `ceil(max(reach, extent)) + extra` da referência para isolar a
  migração. Um domínio sem área útil ou com representação insuficiente falha.
- `contains_center_segment` testa somente geometria convexa, não viabilidade
  cinemática, curva, frenagem ou estados de contato.
- `contains_disk` e `contains_capsule` verificam o envelope XY de raios
  explícitos na tela física. Z, IK, colisões internas e continuidade temporal
  permanecem sob os gates mecânicos existentes.
- `contains_foot` verifica alcance planar e tela; não substitui IK.
- `spider_bridge::continuous::screen_domain` converte o retângulo físico com
  o Scale existente e usa os dados da espécie carregada. A política legada
  de ajuste mínimo de Scale::new permanece inalterada por enquanto.
- Posição inválida é rejeitada, nunca corrigida por teleporte/clamp implícito.
- O mundo é imutável nesta etapa. Mudança de resolução e recuperação de uma
  pose que perdeu a validade são responsabilidades futuras da integração.

A margem de 280 u para generic + 10 u é um teste de regressão, não constante
universal. A checagem das cápsulas reais a cada tick será integrada em H1.2;
esta etapa não certifica que um corpo espacial em movimento cabe no domínio.

## Gate local H1.1

```bash
cargo fmt --all -- --check
cargo test --locked -p spider-world continuous::tests
cargo test --locked -p spider-bridge continuous::tests
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Os cinco testes novos cobrem margem por espécie, oito rumos geométricos,
fronteiras, alcance, cápsulas, valores inválidos e conversão afim em cinco
escalas. Não são testes de locomoção. A suíte existente deve continuar verde.
Nenhum golden é regenerado. O próximo commit H1.2 introduz navegação livre
com execução governada e proteção transacional, usando este domínio.
