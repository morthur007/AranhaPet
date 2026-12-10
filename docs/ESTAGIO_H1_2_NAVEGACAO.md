# H1.2 — execução terrestre contínua (primeira integração)

Base estável B4a-R `a8eefef905c722edbd12ea5f2ae8f1b796212d8f`, seguida
pelo H0/H1.1 aprovado pelo usuário. O patch pressupõe H1.1 já aplicado.
Nenhuma mudança em RON de espécies, goldens, gait, IK ou perfis do cérebro.

`FreeCommand` recebe GoTo, Face, Hold ou Steer (diagnóstico de curvas).
GoTo reavalia distância e bearing a cada tick; retarget não recria o motor.
A chegada exige posição dentro da tolerância e motor assentado. A margem de
frenagem geométrica é antecipatória, não prova física. A fase rotacional é
controlada pelo MotorController persistente. Steer não é uma habilidade do
cérebro; é entrada controlada para ensaios de curvatura. Walk e Creep usam
os limites existentes; Run requer o perfil generic já reconhecido pelo
runtime B4a-R. Run ainda não foi certificado neste domínio.

`FreeRuntime` é opt-in, sem World, rails, NavigationGraph, WindowInput ou
transporte de suporte. Compartilha o MarginGuard, com a mesma margem 8 u,
alternativas e cauda de Stop amostrada. A adaptação de bounds no legado é
logicamente equivalente. O novo caminho também verifica os pés, centro,
juntas planares, âncoras em stance, envelope/COM, Audit espacial e colisão
volumétrica B6, mais cápsulas XY dentro da tela. A cauda de Stop mantém o
preflight planar B6; não é uma prova de colisão contínua 3D futura. Cada
frame efetivamente cometido é auditado espacialmente. Não há teleporte.

A transação clona motor, simulação, observador, margem, comando e evidência.
Se a tentativa falha, Stop é tentado do estado original; se ambos falham,
nenhum tick é publicado, apenas contador diagnóstico. Stop escolhido pelo
MarginGuard também trava Hold. Resume explícito exige estado assentado e
novo comando válido; a chegada é suprimida enquanto latched.

Executar `cargo fmt --all` (rustfmt indisponível no ambiente que gerou o
patch), depois `bash tools/run_stage24_h12_checks.sh`. Logs incluem oito
rumos com heading inicial comum, erro, hash e contadores; repetição pareada
com retarget, arco, Stop, borda, rejeição de objetivo e Hold/resume. O runner
não substitui a revisão dos logs nem os gates integrais legados. Sem
certificação de corrida, círculos completos, alvos ecológicos móveis ou
soak nesta entrega; ampliar amostras antes do gate final H1.5. Sem mudanças
na ecologia, cérebro, salto ou interface desktop.
