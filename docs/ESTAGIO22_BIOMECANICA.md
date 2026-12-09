# Estágio 2.2 — A0/A1: anatomia espacial em shadow mode

Base de integração: `e9fc2c9d823c2226f7560e00816305f4fcedd67b`. Não promove B4a,
não substitui o motor certificado e não altera o formato de seus hashes.

## Contrato

- X/Y do desktop são os do core; Z positivo afasta-se do plano. Todas as
  dimensões mecânicas estão em u canônicas. O OBJ troca eixos para X/Y-up/Z.
- `FrameReport` continua sendo a autoridade planar. `Shadow3D::observe` recebe
  exatamente um frame por tick e a translação do suporte; nunca muda o motor.
- O sidecar `species/anatomy/generic.ron` é opt-in. Os sete comprimentos são
  derivados de l1+l2, multiplicados por um fator experimental e por frações.
  Não representam uma espécie biológica certificada. Não alterar `canon.ron`.
- O solver preserva os sete comprimentos: coxa e trocânter são colineares,
  fêmur/patela e tíbia/metatarso formam pares com deflexão interna fixa, e o
  tarso mantém inclinação definida. A solução analítica fecha os dois pares
  no plano do pole vertical. Falha explícita para alvo inalcançável/singular.
- Molas de segunda ordem usam subpassos fixos dependentes de dt e frequência.
  Pitch vem da aceleração própria, roll de v*omega, abdômen tem atraso.
  Não se trata de dinâmica de forças ou equilíbrio de massa.
- O diagnóstico mede alcance reduzido, segmentos abaixo do plano, velocidade
  XYZ, imobilidade de stance (descontando transporte), distância de cápsulas
  entre patas e variação angular. Folga negativa significa penetração de
  cápsulas. O limite legado planar permanece independente e inalterado.
- A0 não certifica colisão corpo-pata, autocolisão na mesma pata, membranas,
  limites articulares completos, contato de cápsula com o chão nem trajetória
  contínua entre ticks. Não há realimentação do scheduler ou ações novas.
- SVG oblíquo e OBJ indexado são inspeções geométricas, não um renderer GPU.
  As dimensões do corpo nesses previews são provisórias. Falhas de IK
  aparecem em vermelho no SVG e são omitidas no OBJ; jamais se força o pé.

## Execução no Fedora, na raiz

```sh
cargo fmt --all
cargo test -p spider-core
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run --release -p spider-bridge --example biomechanics_probe -- artifacts/stage22
```

O probe executa o MotorController existente diretamente (não a navegação),
com repouso, caminhada, frenagem, giro nos dois sentidos, recuperação e
corrida. Cada tick é observado por duas instâncias idênticas. Os prefixos de
CSV e log são escritos mesmo se um comando motor falhar. `summary.txt` só
existe após o percurso completo; `DIAGNOSTIC_ONLY` nunca significa PASS.
O CSV registra hash planar e métricas espaciais; uma célula vazia indica
nenhuma solução válida disponível para a respectiva métrica. `issues.log`
contém as violações por tick. SVG e OBJ são exportados a cada 30 ticks e ao
fim de cada fase; abrir os SVGs no navegador ou importar OBJ no Blender.

Reexecutar também os gates legados do Estágio 4 (`tools/run_stage4_checks.sh`)
e comparar hashes já congelados. O soak B4a permanece um gate independente.
Para integrar o shadow ao mundo/brain host, chamar `observe_runtime` após
cada Runtime tick bem-sucedido; iniciar um observer por instância e fornecer
um snapshot inicial. O adaptador desconta `world_update.delta`. Não há
integração automática no BrainHost, portanto o soak não mede o novo perfil.

## Próximos gates

1. Medir os traces A0; corrigir singularidades, calibrar dimensões e alcance,
   comparar espelhos, transporte e repetição em diferentes escalas.
2. Adicionar limites articulares, solver de refinamento com continuidade,
   colisões com corpo e COM; medir envelope de alcance e velocidade em 3D.
3. Realimentar a marcha com envelope 3D em perfil opt-in, recertificar o
   motor/navegação (incluindo Run) e recalibrar custos motores antes de usar
   a nova mecânica na inteligência. Preservar o perfil planar.
4. Renderer GPU/desktop separado, malhas, materiais, LOD e transparência;
   depois ações posturais, salto/pouso como capacidade distinta.

Referência conceitual de anatomia: threejs-procedural-animals, MIT,
https://github.com/majidmanzarpour/threejs-procedural-animals/tree/main/src/species/spider.
A implementação Rust é independente, sem transcrição do motor JS. As frações
anatômicas iniciais são inspiradas no perfil wolf da referência e precisam
ser calibradas contra o envelope do AranhaPet.
