# Intervenção 2 — Seda planar e ecologia independente

Base: 4ad58bd9. O motor terrestre aprovado não foi modificado. O modelo antigo
(`procedural_web`, `cross_plane`, `silk`) continua disponível para regressão;
`procedural_planar_web` é o novo laboratório e `Life` usa o novo controlador por
padrão. `procedural_life --legacy-web` seleciona o cenário histórico.

- As oportunidades de ancoragem são amostradas da região escolhida por uma
  semente de terreno independente da população. O próximo fio é escolhido por
  cobertura, distância, acessibilidade e conectividade, com quatro suportes e
  cinco armadilhas como metas provisórias (não uma lista de visitas).
- A seda é cobrada durante o deslocamento da fiandeira. Um fio em deposição é
  representado visualmente e só se torna estrutural/adesivo após o nó ser
  amarrado; a diferença entre o comprimento percorrido e o segmento tensionado
  é material excedente. Interrupções preservam a tarefa; abandono é contado.
- Cada filamento concluído tem dois segmentos elásticos e um nó móvel. Força
  axial F = k max(0,L-L0), integração amortecida a 240 Hz; parâmetros em unidades
  de engenharia. Gumfoot planar: somente metade distal adesiva, ancoragem
  sacrificial, liberação por carga transmitida e retração no plano. A tensão e
  força são reduzidas, não calibradas em newtons; não há elevação vertical.
- A mesma entidade `ground::Prey` serve as duas caçadoras e a nova viúva. Na
  teia, nascimentos, direções e viradas são independentes da posição dos fios.
  Formiga, grilo e lagarta não atravessam o chão. Moscas usam a altitude normal
  do modelo de presas; contato só ocorre quando a esfera alcança o plano.
- A detecção varre um disco contra segmentos adesivos. A presa retida carrega
  a rede no ponto de contato; tensão e esforço desgastam a adesão. Rompimento
  ou desgaste permite fuga da posição atual, sem trajetória de fuga roteirizada.
- O sinal de teia percorre o grafo a partir do contato até a proximidade de
  um pé em apoio. O comportamento usa a estimativa quantizada e a visão local;
  o teste de contato físico é o único que permite enrolar/consumir. Enrolamento
  desconta comprimento real de seda de acordo com o raio da presa, aumenta a
  retenção e exige deposição suficiente para imobilização. Os anéis exportados
  são representação diagnóstica desse comprimento, não um solver de patas ou
  fibras ao redor do inseto. A alimentação varia com espécie/tamanho de presa.
- O metabolismo de laboratório da viúva roda a 0,20×, sem alterar o relógio
  motor, para separar custo de construção e privação acelerada. Isso não é uma
  calibração biológica. Fisiologia global e persistência integral são I3.

## Verificação

```
cargo fmt --all
bash tools/run_naturalidade_i2_checks.sh
```

`out/naturalidade-i2/web-planar.html` utiliza os pontos deformados do Rust a
60 Hz; ative Diagnóstico para ver os tipos de nós e as cargas. O TSV contém
sementes, fios, contatos, capturas, fugas, liberações, rupturas, reparos,
interrupções, refeições, seda, deformação e necessidades. A execução sem
presas é o controle negativo. O gate exige construção em todos os cenários,
ao menos uma alimentação espontânea e uma retração observada entre três
sementes; não exige que todos os insetos sejam capturados. O ZIP preserva
falhas, inclusive se o gate ecológico não for alcançado.

Não há física tridimensional de teias, calibragem de materiais, novas skins,
mundo compartilhado entre os três indivíduos ou restauração integral da teia
no checkpoint. O sistema de orientação e movimento da I1 permanece intacto.
