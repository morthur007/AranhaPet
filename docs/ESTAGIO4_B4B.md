# B4b — preparação deliberada do bote (candidato)

Base: a8eefef905c722edbd12ea5f2ae8f1b796212d8f. B4a-R: oito capturas
espontâneas em três horas por braço, sem salto admitido. Não há evidência
para aumentar alcance, FOV, raio de captura ou velocidade. A causa observada
em 769 ticks Strike de Generic era falta de repouso motor.

A estratégia opt-in `with_deliberate_hunt` mantém o objetivo/target do cérebro
mas emite Hold ao motor se o mesmo proposal J2d aceitaria o bote exceto pelo
repouso. Não cria candidato geométrico, não chama preflight em movimento.
A cada tick revalida alvo, fase, direção, pouso, energia e mundo. A preparação
expira em 150 ticks (2,5 s), com retry de 120 ticks após cancelamento; esta espera
é só para Hunt e não impede fuga reflexa. Captura terrestre, quietude,
perda de alvo e mudanças no mundo prevalecem. Uma preparação rejeitada
pelo preflight volta ao objetivo terrestre. O débito metabólico continua
exclusivo do primeiro tick de um salto admitido. `PreparingHunt` representa
o objetivo motor efetivo, enquanto a trace do Brain preserva sua intenção.
A opção padrão continua legacy para preservar a referência J2d.

Testes dirigidos: aproximação de mosca inicialmente fora do raio Strike,
freio observado, salto, captura após pouso; perda de presa, quietude e reflexo durante
preparação. Os testes antigos de fuga, captura física, metabolismo e fallback
continuam intactos. A mosca estática controlada não prova captura espontânea.

Desenvolvimento (sem soak de uma hora):

    cargo test --locked -p spider-bridge --test jump_behavior
    bash tools/run_brain_resume_checks.sh 120 17 1 quick deliberate

Ablação de estratégia a custo idêntico, candidato e referência pareados:

    bash tools/run_brain_resume_checks.sh 120 17 1 hunt

`cost/` é o candidato e `legacy/` é a referência no perfil hunt. O relatório
registra ticks PreparingHunt, saltos, capturas e associações pós-salto. O
perfil hunt não certifica uma hora nem obriga captura aleatória em 120 s.
Se não houver oportunidades, ampliar só o diagnóstico ou usar ensaios
controlados. Não atribuir causalidade a uma associação pós-salto. Não alterar
pesos de utility antes dos resultados. Habituação e valência permanecem
neutras (CLAUDE.md); nenhum aprendizado novo nesta etapa.

## Ajuste do prazo após replay espacial

Trace real B4b: preparação no tick 43, velocidade zero no 57, repouso
planar no 111, timeout no 163 e pedido de captura terrestre no 215.
No tick 163 a altura era 32.00000106979458 u, ainda fora de EPS=1e-7.
Extrapolação do oscilador original sob Hold prevê cruzamento do limiar
por volta do tick 173; não é um salto medido. O prazo de 150 ticks é
um candidato comportamental, sem alterar a tolerância física ou retry.
O teste de bote após movimento continua obrigatório; confirmar pelo replay.
