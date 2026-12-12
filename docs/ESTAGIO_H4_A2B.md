# H4 A2b — pesquisa espacial de Stop
Base: a0862385e2ab5fe7f945fc3b49e9edd8c746124a (A0–A2 aprovado no Fedora).

A2a: 6/12 aprovados, sem regressões sobre R3. Cinco falhas em Stop
(cápsulas R2/R3, R1/R2 e fêmur L4/corpo); uma falha de alcance durante
swing normal da papa-mosca em Run. O último caso pertence a A3.

## Escopo
O runner habilita ARANHAPET_H4_A02 e ARANHAPET_H4_A2B. Não muda
velocidade, aceleração, janela longitudinal, cadência, tolerâncias,
cooldown ou auditoria. O runtime e os modos históricos não habilitam A2b.

A primeira previsão de Stop é a mesma de A2a. Se ela passa, nenhuma
alternativa é pesquisada. Se encontra interferência de cápsulas ou corpo,
os nomes e o momento da falha vêm dos frames reais da previsão. A busca
propõe, de forma determinística, um novo levantamento (inclusive para
pata sem ameaça radial) ou correção de swing já em andamento. O filtro
barato usa alcance, velocidade, suporte nominal e cooldown; o probe
valida todos os frames até repouso com o IK e a auditoria 3D originais.

A correção horizontal de swing conserva o relógio e a altura:
p(t)=p_original(t)+delta*smoothstep(u)+arc*16*u²*(1-u)².
u é o tempo normalizado restante. Posição e primeira derivada da
correção são zero no instante da edição, e no pouso delta é o novo
deslocamento do alvo. Uma única edição por swing. O trajeto de um novo
levante pode variar altura, duração e offset lateral. A trajetória
real de Stop repete os comandos da previsão certificada e exige
igualdade de FrameReport e fase, além da auditoria integral novamente.

Busca finita, no máximo 48 alternativas adicionais (até dois eventos);
não é otimizador global, nem prova de recuperabilidade. Não reduz
velocidade para salvar uma previsão. Se nenhuma alternativa passa,
rejeita o pedido; a melhor falha diagnóstica fica no replay. A
interferência é prevista pela auditoria exata do ramo, não por um
novo estimador fechado de cápsulas. A amostragem completa permanece
e as buscas adicionais podem elevar o tempo de CPU; A3 deve reduzir
a necessidade de correções e o custo será medido antes de otimizar.

## Gate
A matriz conserva os 12 pontos A02, agora comparados com o baseline
de 6/12. `stop_regressions` requer aprovação dos onze casos exceto o
Run da papa-mosca; `run_boundary` reporta esse caso separadamente.
Nenhum caso ausente ou parâmetro divergente é admitido.
`spatial-search.log` registra reparos/limites da busca; `regressions.tsv`
e as previsões rejeitadas conservam a evidência. `dynamic` continua
aplicando o gate de seleção de cadência anterior.

## Uso
cargo fmt --all
cargo test --locked -p spider-core brake_retarget
bash tools/run_stage24_h4_a2b_checks.sh
