# Entrada no H5

O H5 é a etapa de salto em Phidippus. A pipeline terrestre ainda exige
A5 (ciclos periódicos), A6 (biblioteca de marchas e transições) e A7
(certificação terrestre com curvas, perseguição, interceptação e bote).
A comparação salto × corrida do H5 depende de uma referência de corrida
e captura que tenha passado esses gates.

## Referência H4 para ciclos

A rodada `stage24-h4-a4-NaoQIp` usou freio independente de cinco ticks
na referência A3b e no candidato A4. O executor encerrou com
`H4_A4_SAMPLED_PASS`: matriz 12/12, fmt, Clippy, 11 testes do probe
e 379 testes do workspace aprovados. O benchmark fez 48,104 e
48,022 ticks/s, respectivamente. As transições passaram com 12/12 faixas de fase
e previsão válida de Stop em 2 998 ticks móveis. Os dois fixtures
`Probe` do executável de testes que ainda omitiam o campo `decel`
foram corrigidos para usar o fallback simétrico.

`tools/h4_a5_cycle_diagnostic.py` mede a diferença entre dois touchdowns
consecutivos da mesma pata em regime. Subtrai-se a translação XY do
corpo e comparam-se contatos, pés, juntas, velocidades, altura e
atitude. O TSV também registra o avanço em ciclos do relógio de fase. A diferença de velocidade articular é por diferenças finitas
nos frames a 60 Hz. O diagnóstico prepara a função de avaliação do A5,
sem alterar o agendador. Há 40 ciclos completos no conjunto medido.
Entre os ciclos de `fast-start`, o maior erro de fechamento de junta
foi 2,030 u em Phidippus, 6,756 u em Trochosa e 45,313 u em Latrodectus
(um ciclo amostrado nessa janela). Esse último ciclo tem o mesmo conjunto
de contatos nos dois extremos e posições relativas diferentes.

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/h4_a5_cycle_diagnostic.py \
  artifacts/stage24-h4-a4-NaoQIp/transitions
```

## Referência existente de salto

Os executáveis `jump_spring` e `jump_ecology` foram recompilados no
workspace atual e rodaram em `stage24-h5-baseline-vwG3v6`.

- J2b, rig compacto genérico: 42 configurações aceitas de 192,
  seis buscas de alvo aprovadas em duas orientações e alcance máximo
  de 127,071564 u. Isso mede o executor experimental no rig genérico.
- J2d, três sessões de 120 s: três pousos, três saltos de fuga,
  zero saltos de caça e uma captura registrada no piloto genérico.
  Os picos de tempo de tick ficaram entre 158,5 e 159,8 ms nessa
  rodada, executada enquanto a matriz mecânica também rodava.

Ainda faltam, no rig Phidippus, a demonstração de 2 comprimentos
corporais, a medição do tempo total do salto contra caminhada e corrida
pareadas e a captura confirmada após salto de caça. Os parâmetros
do motor de salto foram preservados nessa rodada.
