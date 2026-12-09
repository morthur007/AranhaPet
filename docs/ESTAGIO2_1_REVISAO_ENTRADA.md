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
