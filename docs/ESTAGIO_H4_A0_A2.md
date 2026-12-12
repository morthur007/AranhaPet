# H4 A0–A2 — preditor e frenagem
Base: `5cd079b0a9d5115f2d3342148fb42bb5dbafe046`.

## Escopo
Opt-in somente no probe H4, por `ARANHAPET_H4_A02=1`. Não modifica
perfís funcionais, parâmetros de marcha, cooldown, os limites 8/6 u,
a capacidade de girar, nem os gates da auditoria 3D. O runtime de
produção e os modos históricos não habilitam o novo planejador.

## A0
`docs/h4-a02-r3-baseline.tsv` contém os doze casos do artifact
`stage24-h4-audit-b-resultados-fedora43.tar.gz`. Os dez FAIL são
nove previsões Stop e uma previsão swing em Run da papa-mosca.
`regressions.tsv` compara o resultado e a velocidade/amplitude,
sem promover o candidato wide-recovery para alterar a matriz.

`benchmark_body_reach` mede a trajetória do corpo + oito predições
num workload sintético em release, em um núcleo. O arquivo
`a02-throughput.tsv` mede os custos inclusivos do motor em previews,
da amostragem espacial e da previsão completa nos rigs reais.
Não equivale a throughput de treinamento, e os tempos são inclusivos
(não devem ser somados).

## A1
A distância discreta de Stop é uma série aritmética. `BodyPath`
usa a própria integração de `Body::update`, inclusive para comandos
em arco. A reserva radial reduzida é calculada sem IK completo;
tanto a fronteira interna quanto a externa são consideradas.
A reserva conservadora utiliza a envoltória do movimento de raiz e
da altura de H3.1. O primeiro tick inseguro define o prazo relativo
de levantamento. `None` significa ausência de violação no horizonte,
não uma prova de alcance infinito. Testes de propriedade comparam
distância de frenagem, margem nominal e primeiro cruzamento com
o integrador e o IK analítico.

## A2
No Stop, cancela apenas levantamentos ainda agendados; os swings
em voo terminam. Se o corpo ainda se desloca, o preditor considera
cada contato e tenta levantar a pata com prazo mais urgente.
Testa candidatos de 50%, 75% e 100% da correção rumo à posição
neutra no corpo ao final da frenagem, sem modificar âncoras existentes.
Compara alcance ao longo do swing, velocidade, cooldown, contatos e
polígono nominal de suporte, incluindo os touchdowns comprometidos.
Um passo novo por tick no máximo. Não há levantamento após parar.
O probe continua a validar o corpo real, a pose, as cápsulas,
as articulações e o Stop integral a cada tick.

Este é um planejador candidato, não uma prova de recuperação de
todos os estados: a factibilidade radial não garante ausência de
colisão. Se a proposta não existir, os gates existentes podem
rejeitar o estado. A melhoria preventiva (A3), a fase compartilhada
(A4), a busca offline e RL não fazem parte deste patch.

## Uso
`cargo fmt --all`
`bash tools/run_stage24_h4_a02_checks.sh`

Teste rápido: `cargo test --locked -p spider-core brake_reach`
Benchmark isolado: `cargo test --release --locked -p spider-core benchmark_body_reach -- --ignored --nocapture`
