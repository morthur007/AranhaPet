# Estágio 2.3 J1 — protótipo isolado de salto

O fechamento B6 continua pendente: falha do BrainHost legado no Bold no
frame 27170 e gate de captura espontânea não demonstrado. J1 não altera
Runtime, BrainHost, navegação, captura, perfis de marcha ou estado do mundo.
Nenhuma aprovação de J1 substitui o B6.

`biomechanics::jump::plan_jump` é um preflight offline de um salto frontal,
partindo da postura nominal assentada do perfil compacto. Usa as âncoras e
anatomia do Frame3D inicial, sem modificar esse frame. Não é ainda uma
primitiva executável no controlador: J2 deve verificar mundo, reentrada no
scheduler, suporte, postura inicial real e proibir interrupção durante o voo.

Distância total experimental 20–100 u. Fases a 960 Hz (16 substeps por tick
canônico):

- 0–100 ms: abaixar corpo 4,5 u; preparar pares I/II, elevar pés dianteiros 6 u.
- 100–150 ms: aceleração cinemática; pares III/IV ancorados e se estendendo.
- 150–350 ms: voo balístico de gravidade efetiva fixa 1800 u/s², sem apoio.
  Velocidade vertical inicial 180 u/s, ápice 9 u acima do lançamento.
- 350–400 ms: pares I/II aterrissam primeiro, freiam e comprimem; traseiras
  completam seu swing e chegam ao solo no final.
- 400–500 ms: oito contatos fixos, corpo volta à altura nominal de 32 u.

O plano tem 481 samples, incluindo t=0, e o replay tem 31 frames a 60 Hz.
A velocidade horizontal de voo é distância total / 0,25 s; a distância de
voo é 80% da distância total. Gravidade e duração são parâmetros de engenharia
na escala canônica, não calibração de Salticidae. Sem força/massa, hidráulica,
controle de atitude, checagem contínua ou dinâmica de impacto. O modelo impõe
uma extensão traseira enquanto os pés estão ancorados; não calcula impulso
pela dinâmica inversa. Nenhuma exigência de polígono estático durante voo ou
apoio parcial de lançamento/pouso; critérios dinâmicos ficam para J2.

Cada substep verifica sete comprimentos, alvos, limites articulares, margem
radial, folga entre patas, velocidade do pé, taxa angular, volume do corpo,
chão e âncoras. A fase aérea começa no instante de liberação (pés traseiros
em z=0 sem stance, único caso permitido); durante o voo interior, todos os
pés têm z>0. A aterrissagem fixa as dianteiras na posição final. O solver
não estica as patas nem move o alvo por conveniência. Falha rejeita o plano.

`bash tools/run_stage23_j1_checks.sh` roda o probe em quatro distâncias e duas
orientações, verifica determinismo pareado e gera HTML com o viewer B6.
Inspecionar com câmera livre, escala de 0,25×, e opção de não seguir corpo.
`substeps.csv` possui fase, pose, velocidade e contagem de apoios a 960 Hz.
A ausência de falhas significa somente aprovação do conjunto amostrado.

A integração ativa de salto, troca de superfícies e ações do cérebro devem
ser tratadas depois da revisão visual e dos gates B6/J1.
