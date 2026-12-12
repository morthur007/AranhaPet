# H4.1 — Cadência e auditoria do limite terrestre

Base: H3.3a validado no Fedora; todos os oito gates PASS. H3.3a
permanece disponível, sem alterações de configuração por padrão.

## Evidência H3.3a

O candidato salticida max-touchdown falha na previsão de Stop do tick 5,
no tick futuro 31: o COM fica fora do polígono após a elevação da tetrada
oposta. Não há falha de alcance nesse frame (reserva 9,307 u). A
estabilização individual é opt-in e não desativa nenhum gate.

A marcha longitudinal anterior tem duas tetradas próximas no tempo,
seguidas por um intervalo longo de oito contatos. Na velocidade >=95% da
solicitada, o replay max-tested registra:

| espécie | fração de oito contatos | maior intervalo | passada em regime |
|---|---:|---:|---:|
| Phidippus regius | 77/343 | 6 ticks | 0,202393 BL |
| Trochosa ruricola | 245/347 | 92 ticks | 0,567 BL |
| Latrodectus occidentalis | 249/345 | 141 ticks | 0,567 BL |

A passada em regime utiliza apenas âncoras consecutivas após touchdowns
completos, sem startup ou recenter. Não é a média H3.3a com recuperação.

## Intervenção

- Primeiro grupo dispara perto de 0,5 u de avanço, segundo aproximadamente
  meio ciclo depois, limitado pela reserva posterior calculada. Lead de
  startup passa a admitir sinal; a alteração dura apenas até o primeiro
  touchdown. A primeira AEP pode ser reduzida na hipótese touchdown-aware.
- Stop totalmente estacionário da papa-mosca: recolhe uma pata por vez,
  opt-in nos novos ensaios. Ainda exige o mesmo polígono, alcance, cápsulas, âncoras, limites
  de juntas e Stop completo. Não se afirma que toda parada irá passar.
- Para amplitude S, a estimativa de período é S/v. O intervalo entre
  tetradas é S/(2v), então duração nominal de swing = S/(2v) - atrasos -
  um tick. Ajusta k = v*T, sem alterar max_foot_speed, limites de segmentos,
  aceleração ou frenagem. A duração de referência vem do k/v atual,
  quantizada ao tick, não de um novo preset arbitrário.
- O limite demonstrado por lobo e viúva continua sendo o cap da janela
  H3.3a. Na papa-mosca a busca geométrica touchdown-aware pode aumentá-lo,
  mas a previsão deve confirmar. Nenhum alvo é garantido.
- H4.1 inclui o Run do perfil funcional como sonda, não certificação.
  Fracasso neste ponto documenta um limite, não uma ordem de relaxar gates.
- Seleção experimental abaixo do Run exige menos tempo com oito contatos
  e passada em regime >=95% do controle; o máximo de passada não é imposto
  independentemente da velocidade. Sem candidato, REVIEW_REQUIRED.

## Execução e artifacts

`bash tools/run_stage24_h4_audit_checks.sh`

8 s de movimento por caso, mais parada. phase-only, pull-paced, run-target
quando distinto, no máximo um midpoint; wide-recovery exclusivo da
papa-mosca. Não repetir a bateria H3.3a. `rhythm.tsv` mostra fração de oito
apoios, maior intervalo em segundos e passada em regime. `walk-window.tsv`
registra AEP inicial e estacionária; replays e previsões rejeitadas são
preservados. H4.1 não declara corrida, perseguição ou transições certificadas.
