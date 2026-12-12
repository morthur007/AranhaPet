# H3.2b — Amplitude, recolhimento e fase

Base local: H3.2a formatado, `stage24-h32a-c4mTj3/local-changes.patch`,
HEAD remoto 338826f. O gate dinâmico H3.2a ainda exige revisão: 96/105
ensaios, com os melhores controles admissíveis `long-curve` (papa-mosca),
`longer-curve` (lobo) e `longer-curve-quick` (viúva). Não é uma certificação
biológica ou do runtime.

## Mecânica

Curva assinada: positiva = abertura lateral do H3.2a; negativa = componente
lateral para dentro. A posição real do pé é usada pelo scheduler, IK,
reserva de velocidade e todas as previsões. O desvio é perpendicular à
corda e limitado a 25% dela; não garante, por si só, redução de raio em
cada frame. Medimos o recolhimento em relação à raiz.

Defasagem opt-in de 0, 1 ou 2 ticks entre pares consecutivos na ordem
4–3–1–2 (hipótese inspirada por estudos de Cupiennius, não dados específicos
das três espécies). Dentro de um grupo, `Swing.elapsed < 0` é uma reserva
pendente: a âncora é imóvel, altura zero, contato físico verdadeiro. O
primeiro tick de lift-off tem elapsed exatamente zero. Contagem e cooldown
são atualizados no lift-off real. `Leg::has_contact()` distingue contato
físico de grupo reservado. `LegMode::is_swing()` mantém o grupo reservado
até todos pousarem; não existe sobreposição de swings de dois grupos.
Recentragem parada permanece síncrona. O tempo de swing aplica-se ao
movimento de cada pata; a janela de grupo pode crescer com a defasagem.
As configurações legadas têm atraso zero e curva zero.

Não há veto de cruzamento planar nos rigs de pesquisa. Preservam-se
invariantes do scheduler, âncoras, alcance, velocidade, COM, articulações,
cápsulas 3D e previsão de Stop/swing. Nada altera anatomia, margem ou
velocidade solicitada. Juntas adicionais fora do plano de flexão do IK
continuam trabalho do H3.2c.

## Matriz

9 variantes x 5 cenários x 3 espécies = 135 ensaios. Controle H3.2a
específico, curva inward isolada, fase isolada, inward+fase, cinco variantes
com lookahead de 0.52 a 1.20 s. As últimas também variam limiar e duração
máxima de swing. São parâmetros de exploração, não passadas garantidas.
A seleção mecânica exige 5/5 cenários, curva inward, defasagem configurada,
curvatura medida em todas as patas, e passada >= max(meta H3.2a, 120% do
controle específico). Se nenhuma qualificar, `NONE` e replay principal do
controle; TODAS as variantes ficam disponíveis para avaliação visual.
O veredito de naturalidade pertence ao usuário, não ao comprimento da passada.

## Evidência

`tools/run_stage24_h32b_checks.sh` não interrompe a geração de visualizações
após uma rejeição. Além do replay de execução e das previsões rejeitadas:

- `walk-workspace.tsv`: faixa longitudinal do tarso relativa ao corpo,
  azimute raiz–pé, recolhimento radial, avanço durante swing e mudança da
  não colinearidade das seis juntas projetadas em XY;
- `walk-phases.tsv`: ticks reais de lift-off e touchdown;
- `walk-overlap.tsv`: área e IoU da interseção das envoltórias convexas dos
  tarsos adjacentes. Não é interseção temporal nem colisão; envoltórias
  incluem regiões não visitadas;
- `workspace.html`: vista superior normalizada por BL, trajetórias
  amostradas e diagrama das fases. Apenas frames aceitos em Walk com
  velocidade positiva; exclui previews e recuperação;
- `stride-calibration/summary.tsv`: parâmetros e métricas comparativas.

Gate visual e evidência dinâmica não substituem os testes de regressão.
