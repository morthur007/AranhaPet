# Estágio H0 — habilidades: auditoria e baseline estável

Status: AUDIT_STATIC_COMPLETE / BASELINE_ACCEPTED_BY_USER. Nenhuma mudança funcional.

## Referências

- Branch de trabalho: stage24-skills.
- Checkpoint B4a-R: a8eefef905c722edbd12ea5f2ae8f1b796212d8f.
- main consultada: 234a35e4483e4a5d403b848d5ca41cf2e1d45834 (B3).
- B6, evidências finais de margem: 97c0167fae4c2ed1e8e88a7c2f439645731ad72b.
- J2d, fechamento da implementação: ea5fe6ef0baa02af991114ce72d7fbc2c901eb19.
- Stage 3 histórico: 4a7707eaa5752fa9088658e481cfa34b65291374.

A árvore da branch foi consultada no GitHub e os módulos centrais foram
inspecionados estaticamente. Não houve execução Rust nem conferência dos
artefatos Fedora B6/J2d. Commit de código não implica aprovação de gate.
Preservar golden/stage2_hashes.txt e golden/stage31_stage3_hashes.txt.

## Inventário e decisão

| Local | Acoplamento | Intervenção H1 |
|---|---|---|
| spider-world/world.rs, graph.rs, navigation.rs | World/Rail/Window, visibilidade, projeção, rotas, suporte | domínio retangular e navegador espacial paralelos ao legado |
| spider-runtime/lib.rs | tick recebe Navigator, World, NavigationGraph; MotorIntent já separado | extrair execução governada compartilhada |
| spider-runtime/world_input.rs | alterações de janelas | manter somente no legado |
| spider-runtime/transaction.rs, margin.rs | contexto transacional e margem recebem mundo legado | generalizar contexto/validadores, conservar rollback e freio |
| spider-bridge/spatial_runtime.rs | TransactionPolicy, Shadow3D, auditoria, envelope | reutilizar proteção com contexto contínuo |
| spider-brain/types.rs, policy.rs | Goal::GoTo rail/s, Candidate rail/s, visits por string | objetivo espacial e chave estável de região; preservar policy |
| spider-bridge/brain_host.rs | candidatos e despacho baseados em trilhos | gerar candidatos livres, manter pose, feedback e captura |
| spider-eco/lib.rs, spider-bridge/eco_host.rs | Span, Ant, Perched, pouso em segmentos | habitat retangular, formigas 2D, moscas pousam em pontos |
| spider-bridge/jump_world.rs, dynamic_jump.rs | preflight exige trecho reto visível | remover somente restrição de trilho no novo ambiente |
| spider-bridge/jump_runtime.rs, brain_host/jump_behavior.rs, eco_host/jumping.rs | suporte de pouso, inputs diferidos, objetivos rail/s | handoff e proposta espaciais; manter relógio e ACK |
| spider-core, spider-render | mecânica/IK; visualização de estados | core preservado; visualização contínua adicional |

Caminhos relativos a crates/<crate>/src. Nenhum crate adicional exigido.

## Contrato preliminar (não API implementada)

SkillRequest: id, habilidade, alvo tipado (posição/direção/presa/região),
parâmetros, tick solicitado. SkillEstimate: duração, custo, envelope,
disponibilidade, motivo. SkillFeedback: id, fase, progresso, tick, resultado,
custo efetivo, evidência ecológica, motivo de falha/rejeição. Uma habilidade
motora exclusiva por vez; interrupção solicitada, não teleporte. Captura
requer confirmação ecológica e ACK; nenhum consumo fictício. Registro de
capacidades separado de temperamento. API final em H9; H1 usa os contratos
mínimos de posição, giro, marcha e parada sem antecipar H9 inteiro.

## H1: sequência proposta

1. Domínio contínuo e envelope; testes de transformação e fronteiras.
2. Navigator livre + execução compartilhada; marcha e giro, freio e proteção
   transacional. Testes com o controlador real antes de integrar cérebro.
3. Ecologia contínua determinística e candidatos/objetivos espaciais; migração
   versionada de memória, sem interpretar rail/s como coordenada XY.
4. Hosts e salto legado adaptado ao domínio, visualização, matriz integrada.
   Não alterar propulsão, limites de pés ou parâmetros de salto antes de H5.

Não criar trilho invisível para simular liberdade. Não substituir o modo legado
até a regressão. Usar coordenadas canônicas e Scale na fronteira; r_canon atual
269.3176721434811 permanece como referência até H2.

## Gates propostos (metas de engenharia, não resultados)

H1: zero violações mecânicas, zero saídas do envelope, zero deslocamento de
âncora durante stance salvo transição física explícita, hashes idênticos no
legado e repetição determinística do contínuo. Testar 8 rumos, trajetórias
curvas em ambos sentidos, alvos móveis, cantos/bordas, mudanças de janelas
inócuas (mesma seed e hash), paradas a partir das velocidades aprovadas.
Meta de chegada 6 u inicialmente, eficiência reta >=80% do deslocamento
comandado na fase de cruzeiro, sem relaxar tolerâncias atuais. Falhas e rejeições
seguras devem ser classificadas separadamente. Medir p50/p95/p99/máximo;
60 Hz = 16.67 ms. Meta inicial p99 <=8 ms para tick integrado, reportar picos.
H2: três perfis admissíveis. H3/H4: repouso estável, corrida superior à caminhada,
interceptação e captura confirmada. H5: 2L mínimo, 3L desejado, 5L exploratório,
velocidade efetiva >=5x caminhada e vantagem sobre corrida pareada; captura real.
H6: fio criado progressivamente com custo, interceptação, vibração, captura e
reparo. H7-H10: captura/consumo, interrupção segura, interfaces e ablações.

## Pesquisa biomecânica inicial

- Phidippus regius: Nabawy et al. 2018, doi:10.1038/s41598-018-25227-9.
  Uma fêmea de 15 mm e 150 mg, 15 saltos; 0.52–0.97 m/s, 18.1–31.6 ms de
  impulsão, até 4L de vão horizontal em nível. 5L observado em descida.
  CT de outro exemplar fornece comprimentos dos sete segmentos. Distinguir
  distância de vão de deslocamento do centro de massa. Não assumir mecanismo
  de catapulta biológico; modelo reduzido de força/potência é candidato H5.
- Trochosa ruricola: candidata Lycosidae terrestre; Ward & Humphreys 1981,
  Locomotion in Burrowing and Vagrant Wolf Spiders (Lycosidae), J Exp Biol
  92:305–321. Extrair curvas velocidade/frequência e razões de apoio/swing;
  não inventar velocidades absolutas enquanto dados não extraídos.
- Latrodectus hesperus: candidata; estudos de Zevenbergen et al. 2008,
  Functional shifts in spider web architecture, e DiRienzo et al. 2020,
  doi:10.1093/beheco/araa080. Separar seda estrutural e adesiva, rede irregular,
  fios de captura, custo e fuga. Projeção 2D é aproximação da teia 3D.

Para cada perfil registrar espécie, sexo, estágio, comprimento corporal,
segmentos, condições de medida, unidade, fonte, incerteza e classe:
medido/derivado/hipótese. H2 fixa anatomia, H3-H6 calibram capacidades.

## Execução local da baseline (Fedora)

Opcionalmente repetir em worktree destacada no checkpoint estável (não
resetar branch de trabalho).
Preservar também arquivos originais dos ensaios B6/J2d, se disponíveis.

```bash
git worktree add --detach ../AranhaPet-H0 a8eefef905c722edbd12ea5f2ae8f1b796212d8f
cd ../AranhaPet-H0
mkdir -p artifacts/h0-baseline
{ git rev-parse HEAD; git status --short; rustc -Vv; cargo -V; uname -a; } \
  > artifacts/h0-baseline/metadata.txt
sha256sum Cargo.lock golden/*.txt > artifacts/h0-baseline/frozen.sha256
# Gate integral B6 (o ensaio abreviado não certifica):
bash tools/run_stage22_b6_checks.sh 10000 3600
# Gate J2d:
bash tools/run_stage23_j2d_checks.sh 120
# Gate B4a-R e desempenho conforme docs/ESTAGIO4_RETOMADA.md.
```

Conferir os status.txt e summary.txt reais; scripts que terminam com zero
podem reportar DIAGNOSTIC_ONLY ou PENDING_REVIEW. Registrar hashes de saída,
configurações, métricas e falhas. H0 aceita a baseline informada pelo usuário;
não promover resultado amostral a prova universal. Se baseline falhar, isolar antes de atribuir regressão a H1.

## Retificação de referência

O usuário confirmou os gates aprovados da B4a-R e criou stage24-skills
exatamente em a8eefef905c722edbd12ea5f2ae8f1b796212d8f; a branch remota
foi conferida. A referência anterior estava três commits adiante: 050bad6,
78852d6 e 8d66d9f (B4b). Não incorporar esses commits ao estágio H.
O congelamento é aceito com base na validação local informada, não em nova
execução independente. A repetição dos runners integrais é opcional para
H0; as regressões permanecem obrigatórias para o fechamento de H1.
