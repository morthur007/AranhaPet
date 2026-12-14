# Intervenção 1 — Locomoção procedural

O motor terrestre experimental está disponível no laboratório. A passada reta ampliada
foi aprovada visualmente. O giro parado ampliado aguarda revisão visual. A API
`spider_bridge::procedural_gait::ProceduralGait` recebe velocidade XY em u/s
no referencial do mundo e guinada horária em rad/s. A mesma instância executa
aproximação, corrida, curva, giro, frenagem e repartida. O motor científico
segue acessível pelas entradas existentes de pesquisa e reprodução.

## Abrir o laboratório

Na raiz do repositório, execute:

```sh
python3 tools/spatial_viewer/serve_procedural.py
```

Abra [127.0.0.1:8765](http://127.0.0.1:8765) em um navegador com WebGL 2.
Use uma aba por instância do servidor, pois a sessão Rust é compartilhada.
WASD ou setas transladam no plano XY. Q/E giram o corpo. Espaço freia. O
seletor troca a espécie, o controle de velocidade escala os comandos, e a
trajetória automática percorre as manobras do ensaio. O Rust publica a pose
a cada avanço e o visualizador usa as juntas e os volumes do rig selecionado.

Gere os três replays offline e a folha de poses com:

```sh
tools/run_procedural_gait_checks.sh
```

Os HTMLs ficam em `out/intervencao1/`. `poses.html` reúne as amostras estáticas.

## Marcha

Os rigs e as tetradas vêm dos arquivos morfométricos existentes. Cada pé
permanece ancorado em XY enquanto apoia. No balanço, o alvo vem da pose corporal
prevista, com interpolação suave e retorno ao chão. A cadência cresce com a
velocidade de translação e com a componente tangencial do giro. A partir
de 20% do teto, a cadência acompanha a velocidade para manter a passada
planejada no máximo de cada direção. Abaixo de 20% (creep), a cadência tem
um piso e a amplitude diminui progressivamente. A excursão no referencial
do corpo é maior no eixo longitudinal do que no lateral. No giro parado,
a mesma regra usa o percentual da velocidade angular e a amplitude em graus.
O alvo de aterrissagem segue a rotação prevista em torno do corpo. Em curvas com
translação, o controlador combina progressivamente a passada de giro com
a de deslocamento. O apoio da tetrada seguinte é verificado no alvo de aterrissagem para manter uma
opção de apoio após frear ou inverter. O governador avalia a pose corrente,
podendo reduzir a translação e a rotação juntas enquanto a tetrada termina
o balanço. As verificações usam alcance, polígono de apoio, chão e folga
entre cápsulas e corpo.

A escala de comparação é L = 164 u para cada rig. Os perfis de
cadência são ajustes funcionais. A *Phidippus* usa uma excursão menor
devido à folga do seu polígono de apoio em tetrada. A base das dimensões
anatômicas está documentada em [H2.1a](ESTAGIO_H2_1A_MORFOLOGIA.md).

## Passada medida em avanço reto

Média da excursão horizontal de cada pé em relação ao corpo, entre decolagem e aterrissagem,
descartando os dois primeiros balanços de cada pata. A velocidade média
do corpo ficou acima de 95% do comando em todos os pontos do teste.

| Espécie | 8% (creep) | 25% | 50% | 75% | 100% |
| --- | ---: | ---: | ---: | ---: | ---: |
| *Phidippus regius* | 10,5 u | 25,8 u | 25,2 u | 25,7 u | 24,4 u |
| *Trochosa ruricola* | 12,3 u | 31,5 u | 32,6 u | 35,0 u | 37,3 u |
| *Latrodectus occidentalis* | 18,8 u | 47,1 u | 47,5 u | 47,8 u | 48,2 u |

Os valores medidos variam com os ticks discretos da marcha e o limitador
geométrico. No giro parado, a excursão a 8% ficou entre 3,3° e 4,8° por
passada, e a 40% ficou entre 8,2° e 12,2° nas três espécies.

O [H4/A5](ESTAGIO_H4_A5_VELOCIDADES.md) já usava limites de amplitude no
motor de pesquisa. A tabela acima mede o percurso do pé no motor
procedural, com o rig e a escala do laboratório.

Para comparar duas execuções do roteiro, use os diretórios das duas versões.
O HTML sincroniza a corrida reta, fixa o corpo no centro e usa a mesma escala
para os dois lados.

```sh
python3 tools/spatial_viewer/compare_procedural.py \
  out/intervencao1-passada out/intervencao1-passada-ampla \
  out/intervencao1-passada-ampla/comparacao-passada.html
```

Para avaliar os dois sentidos do giro parado com o corpo no centro:

```sh
tools/run_procedural_gait_checks.sh out/intervencao1-giro
python3 tools/spatial_viewer/compare_procedural.py --pivot \
  out/intervencao1-passada-ampla out/intervencao1-giro \
  out/intervencao1-giro/comparacao-giro.html
```

## Velocidade e comandos diagonais

O laboratório usa L = 164 u para as três espécies. Os tetos definidos
são 3,4 BL/s (557,6 u/s) para *Phidippus*, 13,8 BL/s (2.263,2 u/s) para
*Trochosa* e 5,22 BL/s (856,08 u/s) para *Latrodectus*. O relógio do
laboratório roda mais rápido para toda a aranha, inclusive as patas e o
giro, preservando a resolução interna do motor. A rampa da translação
chega ao teto no primeiro tick em ou após 0,2 s. O governador ainda
pode reduzir um ou mais ticks para manter o alcance e o apoio.

Pressionar duas teclas de eixos distintos gira o vetor de translação
sem exceder o limite selecionado no controle de velocidade. Na marcha
diagonal, a tetrada recebe uma janela de passada própria. Em guinada
combinada, o motor volta gradualmente à janela da marcha em curva.

Compare a passada diagonal em poses sincronizadas com o corpo fixo:

```sh
tools/run_procedural_gait_checks.sh out/intervencao1-diagonal
python3 tools/spatial_viewer/compare_procedural.py --diagonal \
  out/intervencao1-giro out/intervencao1-diagonal \
  out/intervencao1-diagonal/comparacao-diagonal.html
```

## Resultado do roteiro automático

| Espécie | Pico linear (u/s) | Ticks com redução de movimento | IK inválidas |
| --- | ---: | ---: | ---: |
| *Phidippus regius* | 557,6 | 102 / 1.560 | 0 |
| *Trochosa ruricola* | 2.263,2 | 59 / 1.560 | 0 |
| *Latrodectus occidentalis* | 856,08 | 48 / 1.560 | 0 |

Os testes cobrem as manobras nas três espécies, estabilidade após a parada,
retomada, ancoragem durante apoio e transição para swing, integridade das
sete ligações por pata e 10 mil ticks de comandos combinados por rig. O
protocolo do laboratório foi exercitado com o processo Rust. A validação
WebGL fica pendente no ambiente de execução, que bloqueia sockets locais.
