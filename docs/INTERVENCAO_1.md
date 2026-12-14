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
velocidade de translação e com a componente tangencial do giro. Na translação,
o comprimento da passada também cresce com a velocidade. A excursão no
referencial do corpo é maior no eixo longitudinal do que no lateral. A
cadência do giro parado usa uma amplitude angular própria. O alvo de
aterrissagem segue a rotação prevista em torno do corpo. Em curvas com
translação, o controlador combina progressivamente a passada de giro com
a de deslocamento. O apoio da
tetrada seguinte é verificado no alvo de aterrissagem para manter uma
opção de apoio após frear ou inverter. O governador avalia a pose corrente,
podendo reduzir a translação e a rotação juntas enquanto a tetrada termina
o balanço. As verificações usam alcance, polígono de apoio, chão e folga
entre cápsulas e corpo.

A escala de comparação é L = 164 u para cada rig. Os perfis de velocidade
e cadência são ajustes funcionais. A *Phidippus* usa uma excursão menor
devido à folga do seu polígono de apoio em tetrada. A base das dimensões
anatômicas está documentada em [H2.1a](ESTAGIO_H2_1A_MORFOLOGIA.md).

## Passada medida em avanço reto

Média da excursão horizontal de cada pé em relação ao corpo, entre decolagem e aterrissagem,
após dois segundos de aceleração e acomodação. A velocidade média do corpo
ficou acima de 95% do comando em todos os pontos do teste.

| Espécie | 25% | 50% | 75% | 100% |
| --- | ---: | ---: | ---: | ---: |
| *Phidippus regius* | 7,5 u | 13,8 u | 21,6 u | 24,4 u |
| *Trochosa ruricola* | 16,3 u | 23,3 u | 31,5 u | 37,3 u |
| *Latrodectus occidentalis* | 9,6 u | 21,3 u | 31,9 u | 48,1 u |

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

O limite procedural da *Trochosa* é 280 u/s (1,71 BL/s com L = 164 u).
A corrida reta do roteiro confirmou esse valor pelo deslocamento do corpo.
O preset experimental A6-R3 registra 2.263,2 u/s (13,8 BL/s) com seu
próprio perfil de taxas. A revisão do giro conserva o limite procedural.

## Resultado do roteiro automático

| Espécie | Pico linear (u/s) | Ticks com redução de movimento | IK inválidas |
| --- | ---: | ---: | ---: |
| *Phidippus regius* | 72 | 30 / 1.560 | 0 |
| *Trochosa ruricola* | 280 | 18 / 1.560 | 0 |
| *Latrodectus occidentalis* | 85 | 19 / 1.560 | 0 |

Os testes cobrem as manobras nas três espécies, estabilidade após a parada,
retomada, ancoragem durante apoio e transição para swing, integridade das
sete ligações por pata e 10 mil ticks de comandos combinados por rig. O
protocolo do laboratório foi exercitado com o processo Rust. A validação
WebGL fica pendente no ambiente de execução, que bloqueia sockets locais.
