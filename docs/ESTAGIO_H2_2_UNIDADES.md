# H2.2 — Normalização dimensional e instrumentação

Base: H2.1b estático aprovado, branch `stage24-skills`, commit remoto
`0542102e2437266c608038fa611fca2d4eaa12d6`. A aprovação refere-se aos
resultados Fedora H2.1b (351 testes, cinco gates, três rigs estáticos).

## Contrato dimensional

`L_u` é o comprimento anatômico de referência do rig em unidades internas.
`L_px = L_u * px_per_u`. `R_max` é alcance geométrico, não comprimento
corporal; `R_canon` permanece a referência histórica do motor legado.

| Grandeza | Relativa | Interna | Tela |
|---|---|---|---|
| Distância, comprimento do passo | BL | u | px |
| Velocidade | BL/s | u/s | px/s |
| Aceleração, frenagem | BL/s² | u/s² | px/s² |
| Cadência por pata | Hz | Hz | Hz |
| Taxa angular | rad/s | rad/s | rad/s |
| Tempo | s | s | s |

As três primeiras linhas têm dimensão de comprimento de primeira potência:
converter multiplica ou divide por L, não por L² ou pelo raio. Tempo não
muda com escala gráfica. A translação da tela não afeta magnitudes.
`RelativeMotion`, `CanonicalMotion` e `PixelMotion` são tipos distintos,
validados na construção e desserialização. Zero é permitido para magnitude;
L e a escala devem ser estritamente positivos. Overflow e underflow para
zero de valores não nulos são rejeitados. A conversão não concede permissão
para executar uma habilidade nem valida o encaixe do rig na tela.

Exemplo puramente dimensional: com L=164 u, 3 BL = 492 u, 5 BL/s =
820 u/s, 10 BL/s² = 1640 u/s². Esses números **não são capacidades
certificadas**. Em escala 0,4 px/u, L=65,6 px e 5 BL/s=328 px/s.
Duplicar L_u e dividir px/u por dois conserva os valores em tela, mas
não constitui prova de semelhança dinâmica.

## Instrumentação

`MotionMeter` observa frames terrestres consecutivos, a partir de oito
contatos. Mede comprimento do percurso (soma dos deslocamentos do centro),
velocidade média do percurso, pico de velocidade escalar, picos de aumento e
redução da velocidade escalar, taxa angular, e por pata:

- número de transições swing -> stance;
- cadência = contatos concluídos / tempo observado;
- fração de amostras em stance (fim de tick);
- deslocamento médio entre âncoras consecutivas da mesma pata, em BL
  (None se não houve passo completo).

A aceleração medida é longitudinal em magnitude de velocidade, não a
aceleração vetorial total ou velocidade relativa da pata. A cadência não
conta ticks nem confunde um grupo de quatro patas com uma pata. As medidas
incluem o intervalo escolhido pelo chamador; para cruzeiro, selecionar um
intervalo separado quando houver suporte. O observador não aceita saltos,
transporte de janelas ou frames não consecutivos, não substitui preflight
nem audita todos os invariantes mecânicos. Entrada inválida é rejeitada
sem atualizar os contadores. É instrumentação offline, não custo obrigatório
por tick de produção.

## Gates

- Conversões e round trips em três L e quatro escalas, rejeição de valores
  inválidos e extremos, inclusive leitura RON.
- Os três rigs preservam a normalização por L apesar dos R_max distintos.
- Sequência sintética para validar fórmulas, escala e cadência de contatos.
- Observador transacional em entradas inválidas.
- Medição de marcha real seguida de parada no FreeRuntime genérico B6,
  preservando gates mecânicos (referência histórica, não marcha das novas espécies).
- Rustfmt, Clippy e todos os testes legados.

H2.3 declarará capacidades funcionais e maturidade de cada habilidade
independentemente do temperamento. H2.4/H3 medirão admissibilidade dinâmica;
H4/H5 calibrarão corrida e salto. Nenhum perfil, limite de motor, política,
reserva mecânica ou física da ecologia é modificado por H2.2.
