# H4 — Ensaio de frenagem independente

`BodyLimits.max_decel` é opcional. Em RON, `nav.max_decel: Some(1771.2)`
configura a desaceleração máxima em u/s². O campo também existe no bloco
`body` dos cenários do renderizador. Quando omitido, o valor efetivo é
`max_accel` e o integrador executa a aritmética simétrica original.
Nenhum preset de espécie foi alterado.

O limite de aceleração continua valendo ao ganhar velocidade. O limite
de frenagem vale ao reduzir o módulo da velocidade. Com limites distintos,
uma inversão passa por zero antes de acelerar no outro sentido.
Integral do preditor A1, simulação de Stop A2 e estimativas de frenagem
da navegação usam o mesmo limite efetivo. Auditoria 3D, altura do swing,
rig visual e critérios de suporte, alcance e contato ficaram como estavam.

## Caso congelado de Phidippus

O ensaio usa o stroke de 44,155726495 u, pedido de 0,90 BL/s e aceleração
de 147,6 u/s². O trace com frenagem simétrica é idêntico byte por byte ao
trace correspondente do A4 anterior. O Stop previsto a partir do tick 56
avança 34,317 u até a rejeição de L4 no tick 74, a 7,971199 u de reserva.
Aplicando a frenagem de cinco ticks à mesma velocidade do tick 56
(137,76 u/s), o preditor discreto dá 4,264 u de avanço total.

| Rampa no Stop final | Desaceleração (u/s²) | Avanço medido (u) | Menor margem 3D nas previsões (u) | Resultado |
|---|---:|---:|---:|---|
| 5 ticks | 1 771,2 | 4,920 | 10,422 | PASS |
| 4 ticks | 2 214,0 | 3,690 | 8,066 | PASS |
| 3 ticks | 2 952,0 | 2,460 | 9,748 | PASS |

O Stop final parte de 147,6 u/s. A distância discreta soma as velocidades
depois de cada redução, multiplicadas por 1/60 s. Cinco ticks foi a
menor desaceleração entre as três hipóteses testadas. A escolha também
manteve mais margem mínima nas previsões deste caso.

## Reprodução

Com `out` apontando para um diretório novo:

```bash
cargo build --release --locked -p spider-bridge --example research_motion_probe
ARANHAPET_H4_A02=1 ARANHAPET_H4_A2B=1 ARANHAPET_H4_A4=1 \
  ARANHAPET_H4_BRAKE_BOUNDARY=1 ARANHAPET_H4_BRAKE_TICKS=5 \
  target/release/examples/research_motion_probe "$out" --h4-audit
```

O modo `BRAKE_BOUNDARY` executa apenas o caso primário congelado.
Remover essa variável reexecuta os 12 casos. Sem `BRAKE_TICKS`, vale
o limite configurado no RON ou o fallback simétrico. Com a variável,
a taxa é calculada a partir do alvo de Run de cada espécie e vale para
todo o ensaio. Com velocidade inicial menor, a parada pode durar menos
ticks. A execução registrada está em `artifacts/stage24-h4-max-decel-WRtoVm`.

## Regressões ampliadas

A matriz A4 com A2b e frenagem de cinco ticks aprovou os **12 de 12
casos congelados**, com velocidade e stroke conferidos contra a matriz
original. As sequências de aceleração, redução, retomada e Stop dos
três perfis também passaram. Os seis Stops efetivamente executados
nessas sequências levaram cinco ticks para zerar o avanço do corpo.
Percursos de frenagem medidos no perfil de transição: 3,198 u em
Phidippus, 6,669 u em Trochosa e 2,460 u em Latrodectus.

Em separado, o caminho histórico A0–A2, com o mesmo freio e sem A2b/A4,
aprovou 7 de 12. Comparado ao A0–A2 anterior
(`stage24-h4-a02-AjMpEv`), o ganho isolado foi o `pull-mid` de Trochosa.
Os dois `run-target` e o `pull-paced` de Trochosa ainda reprovam na
previsão de swing nesse caminho. Os dois casos rápidos de Latrodectus
ainda reprovam por interseção fêmur/corpo numa previsão de Stop.
Esses cinco casos passam com o controlador A2b/A4. A comparação
por caso está em `regressoes.tsv` no diretório do ensaio.

Validação de código: fmt, Clippy e 379 testes do workspace aprovados
(10 000 amostras por propriedade). Os testes incluem equivalência
entre o limite omitido e o explícito igual à aceleração, e comparação
do preditor com o integrador usando limites independentes.
A execução ampliada mediu factibilidade mecânica. Ela não repetiu
o benchmark pareado do gate anterior.
