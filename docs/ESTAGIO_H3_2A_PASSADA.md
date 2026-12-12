# H3.2a — Comprimento e curvatura da passada

Base: resultados H3.1 `H3_1_POSE_SAMPLED_PENDING_REVIEW`, sete gates PASS,
45 ensaios. Controle de corpo suave (gain 0.5) e scheduler selecionado do
H2.4-R3. O patch é aplicado **após** o H3.1 formatado e validado.

## Curva de contato experimental

Para u=t/duração, o alvo XY real é `lerp(start,end,3u²-2u³)` mais
`normal * c * 16u²(1-u)²`, onde `c = ratio * comprimento_da_corda`.
A normal é perpendicular à corda, orientada para fora e fixa durante o
swing. Derivadas XY nulas nos extremos. Stance preserva a âncora. Não há
curva em recentering ou yaw puro. `Leg::foot_world()` é a posição real;
`LegMode::foot_world()` continua sendo a interpolação linear histórica.
Nenhuma alteração nos comprimentos, limites ou autoridade 3D. A altura de
swing e a pose corporal continuam como H3.1. A reserva de comprimento
considera corda + 2c; a velocidade usa o limite conservador de derivada
`1.5*corda + 3.1*c`. Opt-in apenas no probe; ratio zero por padrão, sem
alteração intencional dos goldens legados. A API de LegMode não mudou.

## Ensaios

7 variantes por espécie, 5 cenários por variante (105 no total), com
repouso 30 s, creep e walk 6 s, giros nos dois sentidos e recuperação.
Os parâmetros candidatos alteram antecipação, limiar e tempo máximo de
swing, não velocidade solicitada. Controle sem curva; curve-only e
long-straight isolam fatores. Todas as variantes exigem Stop tail 3D;
as candidatas também forecast de swing no início da translação. Mantidos
8 u alcance, 6 u cápsulas, corpo/solo, COM, IK, velocidades e ancoragem.

Seleção somente se os cinco cenários passaram, média de deslocamento
entre âncoras >= 110% do controle, >= 0.20/0.18/0.16 BL (papa-mosca/lobo/
viúva), e o menor entre os oito picos individuais de desvio lateral >=
0.003 BL durante a caminhada solicitada. A média de passos é a do medidor
H2.2 (inclui recuperação), não comprimento do arco. O TSV de swings
completos contém corda, arco XY e desvio máximo; em ensaio interrompido,
só registra swings completos de frames aceitos. Não confundir uma curva
planejada/prevista com uma executada. Selecionar maior passada média
entre elegíveis, sem inferir estética. NONE mantém controle no replay
principal e retorna reprovação, mas preserva todos os replays.

Os valores de curva e alvo são hipóteses de engenharia. O modelo ainda
não possui defasagem por pata ou graus de liberdade adicionais no IK
anatômico. H3.2b/c ficam para depois de observar o resultado real.

## Execução

`bash tools/run_stage24_h32a_checks.sh` — todos os gates, visualização
inclusive quando dynamic falha. `index.html` links para as 21 variantes.
