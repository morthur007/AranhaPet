# Intervenção 2 — Salto, caça e ecologia funcional

O laboratório de caça usa os rigs e a marcha procedural da Intervenção 1.
A arena plana tem limites, obstáculos e pontos de interesse em coordenadas
canônicas. As trajetórias terrestres testam a folga da aranha ao longo do
deslocamento e desviam por vértices visíveis do contorno dos obstáculos.

| Presa | Comportamento no ensaio |
| --- | --- |
| Formiga | Anda no chão e foge quando a aranha se aproxima |
| Mosca | Decola, percorre um arco e volta a pousar |
| Grilo | Alterna arrancadas com trechos lentos e emite pulsos vibracionais |
| Lagarta | Avança lentamente pelo chão |

A papa-moscas observa, orienta, aproxima-se, prepara e executa o salto,
pousa e se recupera. A preparação agacha com os pés apoiados e a impulsão
estende a postura. No voo, o centro do corpo segue uma parábola e as patas
se recolhem e estendem usando a cinemática inversa do rig. A gravidade
passa da escala física para unidades canônicas pelo comprimento do rig.
A preparação desacelera o agachamento antes da impulsão. O corpo inclina
no voo, as patas dianteiras e traseiras recolhem em proporções diferentes,
e o pouso absorve o contato com as patas apoiadas. Duração, amplitude de
agachamento e recolhimento das patas são ajustes procedurais de laboratório.

A aranha-lobo detecta por visibilidade ou vibração recente, persegue e estima
um ponto de interceptação. A espreita tem uma fase própria de aproximadamente
0,18 s, com o corpo baixo e avanço lento. O bote usa a marcha terrestre com
uma rampa de aceleração própria, mira definida na saída e recuperação
progressiva da postura. As duas aranhas
precisam entrar na distância de contato para reter a presa. Um ataque pode
errar, e a perda de contato antes da imobilização permite que a presa escape.
A alimentação leva tempo e termina com a presa no estado consumida.

## Ensaios reproduzíveis

| Aranha | Presa | Até o fim da alimentação |
| --- | --- | ---: |
| *Phidippus regius* | Mosca | 2,873 s |
| *Phidippus regius* | Formiga | 1,907 s |
| *Trochosa ruricola* | Grilo | 1,683 s |
| *Trochosa ruricola* | Lagarta | 1,474 s |

| Ensaio | Medida anterior | Medida refinada |
| --- | ---: | ---: |
| Salto em direção à mosca | 1,55 BL | 1,68 BL |
| Salto em direção à formiga | 1,60 BL | 1,76 BL |
| Pico de velocidade no bote ao grilo | 6,31 BL/s | 12,42 BL/s |
| Pico de velocidade no bote à lagarta | 6,16 BL/s | 12,42 BL/s |

Os quatro roteiros encerraram após uma captura. O teste de fuga reproduz
um ataque fora de alcance e uma perda de contato após a retenção.
Também há verificações de repetição determinística, contorno de obstáculos,
gravidade no voo, pouso e decolagem da mosca, vibração do grilo e sequência
de estados até o consumo.

Execute na raiz do repositório:

```sh
tools/run_procedural_hunt_checks.sh
```

Abra `out/intervencao2/index.html` para escolher um replay. A reprodução
inicia a 0,25× e para no fim da alimentação. Os atalhos selecionam as fases
de preparação, salto, pouso, espreita, bote e alimentação quando presentes. O gerador exporta as juntas
resolvidas, a posição da presa e os estados da caça. A trilha JSONL e o
resumo TSV permitem inspecionar o mesmo ensaio sem a interface gráfica.
