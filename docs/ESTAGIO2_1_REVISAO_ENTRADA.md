# Estágio 2.1 — revisão cirúrgica da entrada do giro

## Evidência de entrada (Fedora, HEAD 91ef049)

A sondagem de 1.134 casos (stride 30) produziu 295/378 casos certificados
em `legacy`, 210/378 em `settled` e 366/378 em `preferred`. A certificação
exige folga >= 8 px, nenhuma violação e, na estratégia preferencial, o
primeiro grupo solicitado. A invariante física permanece 6 px.

As 12 falhas de `preferred` concentraram-se nestas duas posturas:

| v antes da frenagem | ticks de reta | erro residual (px) | taxas CW reprovadas | pior folga (px) |
|---:|---:|---:|---|---:|
| 35 | 60 | 0.266666667 | .01 .02 .03 .04 .06 .08 .30 | 5.452729886 |
| 45 | 120 | 0.150000000 | .01 .02 .03 .06 .30 | 5.452729886 |

Em ambos os casos o grupo B começou antes do A; nas outras 19 posturas a
preparação deixou erro residual zero. O código atual aceita até 0.35 px
em `turn_entry().settled` e permite fallback para outro grupo quando a
preferência não atende seu próprio gatilho. A associação é forte, mas
não prova que eliminar o erro residual basta: comparar intervenções.

## Contrato da revisão

- `Simulation::step`, `step_with_turn_group` e a espécie original continuam
  como controles experimentais; manter os hashes congelados do Estágio 2.
- Preparação mais precisa somente em API explícita, com os mesmos swings,
  limites, cooldown e IK. Tolerância de postura não é tolerância física.
- Prioridade estrita somente até o primeiro swing de um giro. Quando algum
  grupo pede passo, o solicitado pode iniciar se estiver elegível. Nunca
  interromper swing ativo, violar cooldown ou adiar emergência de alcance
  de outro grupo. Se a tentativa não for admissível, não avançar o estado.
- Rastrear gatilhos no tick previsto e grupo efetivo. Medir preparação,
  giro e recuperação; testar reversão após preparação, interrupção e retomada.
- Não alterar geometria, golden, invariantes ou navegação neste candidato.
- A grade discreta não é prova de segurança contínua entre taxas nem em
  estados não amostrados. Não publicar tabela runtime automaticamente.

O teste de caracterização reproduz o fallback legado, que permanece
intencional nessa API. A correção será testada em APIs separadas.

## Executar a revisão

```bash
cargo fmt --all
bash tools/run_stage21_checks.sh 30
```

A grade principal preserva `legacy`, `settled`, `preferred` e adiciona
`precise` (preparação precisa + preferência antiga) e `strict` (preparação
precisa + prioridade estrita). Com stride 30: 21 estados, 15 magnitudes
(.01 .02 .03 .04 .06 .08 .12 .20 .30 .40 .50 .60 .80 1.00 1.20), dois
sentidos e cinco estratégias = 3.150 casos. O estado 45/120 é sempre incluído,
mesmo com stride que não o amostra. A tolerância experimental 1e-9 px é
um critério de postura; o `settle_threshold` normal permanece 0.35 px.

Em `turn_probe.csv`, `first_trigger` guarda o primeiro tick em que algum
grupo solicita passo; `first_swing_trigger` guarda o tick do swing e o
anterior. Tuplas: (grupo, needs_step, can_start, reach_emergency).
Erros de prioridade incluem os gatilhos no campo `error` e não certificam
uma taxa. `turn_paired.csv` separa os ganhos da precisão e da prioridade.
A recuperação de meia-volta continua legada na grade principal para
isolar as intervenções de entrada.

`turn_transitions.csv`: 270 ensaios (repouso e duas regressões, nove taxas
.12–1.20, dois sentidos e cinco protocolos). Interrupção antes/durante o
primeiro swing, reversão após parar e preparar de novo, retomada após
interrupção e após meia-volta. A recuperação usa recentralização precisa;
não há reversão instantânea nem interrupção forçada de swing. A retomada
anda 120 ticks a 45 px/s. `turn_transition_summary.csv` agrega os resultados.

O gate proposto exige todos os casos `strict` até 0.30 na grade principal
(e todos os protocolos de transição amostrados até 0.30) com zero violações,
folga >= 8 px e política correta. Taxas maiores são exploratórias: falhas
não são escondidas, mas não bloqueiam a meta de 0.30. A suite Rust pode
continuar falhando no cenário legado de eficiência do Estágio 3; isso não
é corrigido por esta revisão. Nenhum resultado permite adoção automática
pelo navegador. Nenhuma simulação Rust foi executada no ambiente de
preparação: validar no Fedora e analisar os CSVs antes de escolher a política.
