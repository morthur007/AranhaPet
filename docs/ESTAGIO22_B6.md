# B6 — Fechamento amostrado da locomoção espacial

## Base e perfil

Relatório B5 local `f446cc051231abb0ec4890372ef9ce84bccef7e8`: 24/24,
322300 ticks ativos, zero brakes/holds/rejected, cobertura=true. O remoto
consultado ainda apontava para B4 (`71923f93f68f68bd47b100c5ee1ead191023cf0c`).
Patches B6 pressupõem B5 aplicado e Rustfmt executado conforme relatório.
Perfil fixo `compact145-110`, sem alteração de raízes, comprimentos,
contatos, gait planar, parâmetros do cérebro, R_canon ou modelo motor.

## Colisão volumétrica

`check_body_clearance` exige um plano separador para cada cápsula contra
cada elipsoide, usando o normal do ponto mais próximo do segmento no espaço
escalado. O gap é um limite inferior conservador, não distância exata.
A única exceção é a coxa no próprio prosoma: raiz interna, movimento para
fora e esfera distal separada. Abdômen sem exceções. Teste de altura dos
elipsoides sobre z=0. O abdômen passa de x=-58 a x=-66 u: a triagem do
replay B4 detectou interferência nas coxas traseiras com x=-58; x=-66
removeu a interferência na amostra. O WebGL e OBJ usam a nova posição.
SVG continua sendo aproximação oblíqua diagnóstica. Não se testam aqui
olhos, pedipalpos, pelo, ou colisões contínuas entre amostras. O volume
visual não substitui o envelope planar que serve ao cérebro/navegação.

## Hosts e recuperação

`BrainHost::with_spatial(anatomy, limits)` instala a proteção em host novo.
`EcoSession::new` aceita esse host sem alteração de escala ou relógio.
`spatial()` expõe evidências e pose. Caminho legado continua padrão.
Enquanto Hold espacial estiver latched, a decisão não é despachada,
feedback informa blocked, arrived é suprimido e não se libera capture.
`resume_spatial()` (também em EcoSession) é explícito e exige assentamento;
retoma a fonte salva e replaneja Navigation conforme B5. Não há retries
infinitos automáticos. Erro terminal mantém o contrato original dos hosts:
a transação motora não implica rollback dos relógios ou da decisão cerebral
que precedem o tick; a sessão falha fechada e não pode continuar após erro.
A verificação legada adicional do BrainHost continua em vigor.

## Gate

`cargo fmt --all` e `bash tools/run_stage22_b6_checks.sh 10000 3600`.
24 casos ativos B5 com teste de corpo em todo tick e CSV de gaps; 3 sessões
pareadas (generic, bold, shy) de 216000 ticks nominais cada, seed 17,
comparação do motor, decisão, feedback, eventos, presas, drives e captura.
Pode haver um tick extra para drenar uma captura na fronteira. Exige ao
menos uma captura espontânea no conjunto completo; teste unitário exercita
captura controlada e ACK. Mede média, p99 e máximo em ms/tick do host real
legado e espacial; medidas de relógio são somente evidência, não hash.
Os testes B5 injetam falhas de transação/frenagem/rollback. Runner conserva
logs e erros; aprovação requer Rustfmt, Clippy, testes, viewer tests, B5
ativo integral e sessões integrais. Ensaio abreviado é diagnóstico.

`B6_SAMPLED_PENDING_REVIEW` não é certificação universal nem prova de tempo
real; fechar após revisão dos resultados. Stage 2.3 J1/J2: salto analítico
com preparação, propulsão traseira, voo sem stance, contato dianteiro,
recuperação e preflight da trajetória. Ações aéreas precisam de invariantes
próprias. Não introduzir exceções globais na marcha. Depois retomar Estágio 4
(modelo motor/comportamento e ecologia). wgpu e estética final permanecem
fora deste gate.
