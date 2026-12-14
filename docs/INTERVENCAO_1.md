# Intervenção 1 — Locomoção procedural

O motor terrestre experimental está disponível no laboratório. A API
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
velocidade de translação e com a componente tangencial do giro. Em baixa
velocidade a passada encurta, e cada perfil tem seu comprimento de passada,
duty factor e altura de elevação. O governador avalia a pose corrente,
podendo reduzir a translação e a rotação juntas enquanto a tetrada termina
o balanço. As verificações usam alcance, polígono de apoio, chão e folga
entre cápsulas e corpo.

A escala de comparação é L = 164 u para cada rig. Os perfis de velocidade
e cadência são ajustes funcionais. A *Phidippus* usa uma excursão menor
devido à folga do seu polígono de apoio em tetrada. A base das dimensões
anatômicas está documentada em [H2.1a](ESTAGIO_H2_1A_MORFOLOGIA.md).

## Resultado do roteiro automático

| Espécie | Pico linear (u/s) | Ticks com redução de movimento | IK inválidas |
| --- | ---: | ---: | ---: |
| *Phidippus regius* | 72 | 69 / 1.560 | 0 |
| *Trochosa ruricola* | 280 | 97 / 1.560 | 0 |
| *Latrodectus occidentalis* | 85 | 35 / 1.560 | 0 |

Os testes cobrem as manobras nas três espécies, estabilidade após a parada,
retomada, ancoragem durante apoio e transição para swing, integridade das
sete ligações por pata e 10 mil ticks de comandos combinados por rig. O
protocolo do laboratório foi exercitado com o processo Rust. A validação
WebGL fica pendente no ambiente de execução, que bloqueia sockets locais.
