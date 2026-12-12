# H4 A4 — Linha de base para a fase compartilhada

A execução `stage24-h4-a3b-DBfMvk` aprovou o governador de referência
nos três perfis amostrados. O log anterior continha os resultados físicos
aprovados, mas gravava sequências literais de nova linha no resumo.
O parser do gate não encontrava os campos de status e velocidade.
A correção também restaura os delimitadores dos registros de rejeição
e do status final do trace.

O A3b aprova os tetos testados de 0,7425, 1,22 e 0,45 BL/s para
Phidippus, Trochosa e Latrodectus. A matriz A2b anterior ainda registrava
a reprovação de Phidippus a 0,90 BL/s. Esse alvo fica fora da faixa
observada aqui.

## Medição da fase

Após um A3b aprovado, executar `python3 tools/h4_a4_baseline.py <diretório-do-A3b>`.

- `a4-baseline.tsv` mede, por pata, o avanço do corpo entre dois touchdowns,
  o avanço entre touchdown e liftoff e o fator de apoio em tempo. A fração
  com oito apoios usa todos os frames da janela em regime do segmento.
- `a4-touchdown-phase.tsv` usa touchdowns de uma pata de referência como
  fase zero e normaliza o avanço corporal dentro de cada ciclo completo.
  Um deslocamento de ±0,5 ciclo corresponde à meia volta de fase. A pata
  de referência é selecionada pela ordem dos nomes, para reprodução.
- Janelas sem ciclos completos têm contagem zero e métricas vazias. Nos três
  downshifts amostrados, a janela foi curta demais para medir um ciclo
  completo. Ensaios de regime lento mais longos são necessários para
  ajustar a fase nessa velocidade.

| Espécie | Ciclo em fast-start (BL) | Excursão em apoio (BL) | Fator de apoio | Tempo com oito apoios |
|---|---:|---:|---:|---:|
| Phidippus regius | 0,285 | 0,173 | 0,609 | 23,3% |
| Trochosa ruricola | 0,569 | 0,346 | 0,607 | 20,0% |
| Latrodectus occidentalis | 0,570 | 0,397 | 0,697 | 32,0% |

A medição fornece a referência para comparar o agendamento por distância
e fator de apoio do A4. O próximo gate exige alternância e continuidade
sob as mesmas verificações espaciais, incluindo Stop assíncrono e retomada.
O agendamento A/B por fase compartilhada ainda está pendente.
