# B5 — Runtime espacial ativo, opt-in

Base remota: `71923f93f68f68bd47b100c5ee1ead191023cf0c` (branch
`stage22-biomechanics`). B4: 104/104 combinações, 26 casos por perfil,
325662 frames por perfil, nenhum erro estrutural/planar. O usuário aprovou
visualmente `compact145-110`, selecionado para o B5 sem mudanças nas proporções.

## Contrato

- `Runtime::tick` permanece o caminho legado. `TickContext` e o driver permitem
  usar exatamente o mesmo runner, sem duplicar planejamento, transporte ou fuzz.
- `TransactionPolicy::tick` clona Runtime, Simulation, Navigator, World,
  NavigationGraph e o estado privado do validador. O lote de mudanças é
  aplicado a cada candidato descartável; só o candidato aceito é publicado.
  Callbacks devem ser livres de I/O e possuir estado realmente clonável.
- `SpatialRuntime` usa a anatomia compacta B4, limites articulares, margem de
  alcance, folga e taxa do auditor B2, âncoras e velocidade 3D de Shadow3D,
  invariantes planares, zona segura e pés na tela. O snapshot inicial é feito
  sobre uma cópia para não alterar o cache IK legado. A auditoria acumulada
  conta somente ticks efetivamente aceitos (não o snapshot inicial).
- Uma rejeição tenta Hold a partir do estado original. Hold usa o controlador
  existente (não zera velocidade). Se aprovado, fica latched até uma chamada
  explícita de resume com motor assentado. Resume replaneja a navegação a
  partir da posição atual, ou restaura Face/Hold. O controlador externo não deve
  trocar o objetivo enquanto o latch está ativo sem definir política própria.
- Se ambos falharem, nenhum estado mecânico, observador ou lote é efetivado.
  O contador de rejeição avança. O chamador deve conservar o lote para retry
  ou abandonar a execução com diagnóstico. Não há garantia de recuperação
  universal, nem de que a próxima frenagem seja sempre viável.
- Cérebro/ecologia, envelope mecânico, goldens, perfis de velocidade e hashes
  não são modificados. O driver ativo ainda não é instalado automaticamente
  em BrainHost/EcoHost. Não há teste volumétrico pata-corpo nem colisão contínua
  entre ticks; não alegar certificação física geral.

## Validação

`cargo fmt --all` e `bash tools/run_stage22_b5_checks.sh 10000`.
O runner conserva logs, diff local, CSV e erros por caso. 18 cenários/mirrors
mais seis fuzz (três seeds × Walk/Run). Espera-se 322300 ticks por perfil
(325662 menos os dois replays diretos de 1681 frames do B4). O gate exige 24/24,
igualdade integral das métricas planares e hashes, contagem exata de frames,
transporte, roll, velocidade >=199, nenhum fallback/rejeição em casos nominais.
Os dois replays de curva direta já foram aprovados no B4; não são Runtime.
Testes separados injetam rejeições para exercitar Hold e rollback, incluindo
lote de transporte e retry. Isso é distinto da aprovação nominal.

## Depois do B5

B6: revisar evidência, testar geometria contra o volume corporal, política de
recuperação/timeout e integrar explicitamente aos hosts (sem promoção silenciosa
ou redefinição de R_canon), recertificação e documentação. Medir custo de clones
em carga real antes do uso desktop. wgpu e ações complexas ficam fora do gate.
