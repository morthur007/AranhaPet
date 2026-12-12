# H4 A5 — otimização offline de ciclos periódicos

Base: `362659707a0cf33f04bc930ced78a7efa84a29df`, A4 aprovado com
frenagem independente em cinco ticks (ver `ESTAGIO_H5_PRE_REQUISITOS.md`
e `ESTAGIO_H4_FREIO_INDEPENDENTE.md`). A5 não altera a desaceleração,
morfologia, limites anatômicos, nem configurações de produção. O runner
reproduz o freio de cinco ticks, salvo override explícito e registrado.

## Objetivo e espaço de busca

Busca (μ+λ)-ES determinística em Rust, sem novas dependências. A seleção
elitista e adaptação escalar de mutação **não são CMA-ES completo**.
A escolha reduz o risco de uma implementação numérica de covariância
antes de medir a qualidade do proxy. Substituir o gerador de populações
por CMA-ES não deve exigir mudanças no auditor.

Há 27 coordenadas normalizadas: amplitude solicitada, razão entre ciclo
e stroke, fator de apoio e, para cada um dos quatro pares homólogos,
deslocamento longitudinal e lateral da âncora neutra, curvatura,
escala de altura, defasagem do levantamento e escala de duração.
AEP/PEP são recalculados sobre a âncora modificada pela geometria
existente. Não se alteram comprimentos de segmentos, raízes ou massa.
A configuração é bilateral e restrita a retas; assimetria é posterior.

As nove tarefas são Creep/Walk/Run das três espécies, com velocidade
exata dos alvos funcionais. A busca não otimiza a velocidade nem aceita
derating. Cada tarefa recalibra uma referência A4 nominal ou curta
e executa a certificação antes da evolução. Não usa o número de
touchdowns da inicialização como evidência de regime.

## Separação proxy/certificado

1. Cada candidato é integrado pelo scheduler A4 real, sem cápsulas/IK
   anatômico. Janelas longitudinais são calculadas com reserva de 10 u.
   Invariantes planares, ciclos completos e alternância são exigidos.
   Margens radiais conservadoras, previsão de prazos por evento,
   previsão de Stop amostrada e COM nominal influenciam o ranking.
   O proxy pode rejeitar soluções que um reparo A2b salvaria: não é prova
   de impossibilidade física e não é certificado de segurança.
2. Após a evolução, os melhores sobreviventes são reexecutados no
   `run_case` com a auditoria espacial A2b/A4 intacta, incluindo previsão
   de Stop de cada estado aceito e replay dos swings corrigidos.
3. O score espacial é medido do TSV real, em todos os intervalos
   touchdown–touchdown da mesma pata após dois ciclos de aquecimento,
   removendo **somente** translação XY. Inclui fechamento de todas as
   juntas, pés, diferenças finitas das velocidades articulares, pose,
   velocidade do corpo, contatos, variação de comprimento do ciclo,
   intervalo A/B, oito apoios e maior lacuna.
4. A seleção exige pelo menos cinco ciclos por pata, alternância sem
   entradas repetidas, ausência de overlap entre grupos e o percurso
   exato previsto pelo integrador. Os limites físicos originais não
   são modificados. A referência certificada permanece disponível.
   Sem referência válida, exige-se ciclo mínimo por pata de 60% do
   stroke de referência antes da busca. Uma alternativa com referência
   tem de melhorar o score real, manter pelo menos
   95% do menor ciclo médio por pata, não aumentar o erro médio de
   fechamento articular em mais de 10% + 0,002 BL e não aumentar oito
   apoios em mais de três pontos percentuais. Esses critérios são
   hipóteses de engenharia, não medidas biológicas.

Os nove pontos certificados são gate de disponibilidade; `REFERENCE_RETAINED`
não significa ganho. `IMPROVED`, `NEW_CERTIFIED_POINT` e
`NO_CERTIFIED_POINT` distinguem os resultados. O A5 não prova que
a marcha global é ótima. Interpolação, mudanças de velocidade/âncoras
entre presets e retomada com um preset diferente pertencem ao A6.
Nenhuma saída é automaticamente instalada como configuração de produção.

## Rodar

```bash
cargo fmt --all
cargo test --locked -p spider-bridge --example research_motion_probe a5_
bash tools/run_stage24_h4_a5_checks.sh
```

Padrões: população 24, 16 gerações, até 4 finalistas 3D por ponto
(mais uma ou duas referências). O proxy usa threads independentes
com seed e ordenação estáveis. Não há garantia bit a bit entre máquinas.
Ajustes de orçamento:

```bash
ARANHAPET_H4_A5_POPULATION=48 \
ARANHAPET_H4_A5_GENERATIONS=80 \
ARANHAPET_H4_A5_AUDIT=8 \
ARANHAPET_H4_A5_THREADS=8 \
ARANHAPET_H4_A5_SEED=20261212 \
bash tools/run_stage24_h4_a5_checks.sh
```

`tail -f artifacts/stage24-h4-a5-*/dynamic.log` exibe o progresso; use
o diretório específico impresso pelo runner para evitar logs misturados.
O tempo da auditoria completa é separado do proxy, e o custo depende
fortemente de reparos espaciais. Não há nova bateria completa A4 dentro
deste runner. Reexecute A4 após escolher os presets se houver dúvida
sobre regressão de sua implementação.

## Artefatos

- `a5-scorecard.tsv`: nove pontos e veredito independente do runner.
- Por espécie: `a5-points.tsv`, `a5-selected.ron`.
- Por pace: `proxy-search.tsv`, `proxy-throughput.txt`, `audit.tsv`,
  `selected.ron`, replay selecionado, e subdiretórios de cada execução
  espacial com `preset.ron`, `walk-window.tsv`, `walk.tsv`, eventuais
  caudas rejeitadas, `certified.ron` ou motivo da rejeição.
- `index.html`: comparação dos replays reais, inclusive candidatos
  rejeitados; workspaces dos selecionados.
- `metadata.txt`, `local-changes.patch`, `SHA256SUMS`: proveniência
  e hashes das configurações/traces produzidos.

O arquivo RON descreve a configuração reconstruível do ponto, incluindo
o limite de desaceleração efetivo e o contexto do scheduler. A6 deve
consumir o preset com a geometria correspondente, sem inferir validade
de um ponto intermediário nem substituir âncoras em apoio por teleporte.
