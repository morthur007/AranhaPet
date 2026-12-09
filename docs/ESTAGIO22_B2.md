# Estágio 2.2 B2 — calibração e cobertura espacial

Base real: `03c7fc7313e5eb6ad2a6eb14c2ecde9b7316fc77`, branch `stage22-biomechanics`.
O perfil planar permanece autoridade. Não se altera gait, world, runtime,
brain, eco, goldens nem a anatomia 3D padrão. B2 não certifica um novo motor.

## Calibração pareada

`cargo run --release --locked -p spider-bridge --example biomechanics_calibrate -- artifacts/stage22-calibration`

24 candidatos (4 fatores de comprimento × 3 alturas × 2 deflexões), todos
sobre a mesma sequência planar de 2221 frames incluindo tick zero. A tabela
registra o hash do motor e as falhas; candidatos não são promovidos automaticamente.
`species/biomechanics/generic.ron` define limites experimentais: seis ângulos
**não assinados** entre segmentos consecutivos (0 = reto), margem radial 8 u,
folga entre cápsulas 6 u e velocidade angular de segmento 720 graus/s.
Não são limites biológicos comprovados, nem definem eixos de dobradiça.
O solver não é restringido por esses limites; o auditor reprova a pose.
A taxa de segmento é medida no mundo (inclui rotação corporal), não é velocidade
articular relativa. O CSV de articulações registra mínimos/máximos observados.
A primeira triagem não inclui curvas nem transporte; isso pertence à etapa seguinte.

## Cobertura Runtime

`cargo run --release --locked -p spider-bridge --example biomechanics_world -- artifacts/stage22-world 10000 rail_corner_smooth`

Cada cenário RON de mundo (exceto o fixture negativo `z_tie_rejected`) e seus
espelhos configurados usam `run_scenario_observed`, com o mesmo envelope e
runner canônico, em pares sem/com observador. Compara métricas planares exatas.
Fuzz usa três seeds, Walk e Run, e pares de hashes; mundo fixo no fuzz. Cenários
com janelas móveis passam o delta externo real para o observador. Dois shadows
independentes devem concordar por tick. Falhas espaciais ficam nos logs sem
alterar a trajetória; erros do runtime e métricas planares ficam separados.
O gate exige zero falhas, transporte não nulo, roll exercitado, velocidade
corporal observada >=199 u/s, arquivo de poses selecionado e >=10000 ticks por
caso de fuzz para `PASS_SAMPLED_SHADOW`. Um protocolo curto é só diagnóstico.
`world.csv` registra todas as linhas, mesmo casos reprovados; erros estruturais
podem interromper a execução e devem ser preservados como falha de infraestrutura.
A ordem dos argumentos opcionais depois do ID de gravação é fator de comprimento,
altura, deflexão proximal e distal. Sem parâmetros usa o sidecar existente.
Repetir a cobertura para candidatos promissores sem sobrescrever o baseline.
`poses.jsonl` contém cada tick observado, geometria real, raios e alvos; `null`
indica IK inválida. Não se fabrica pose alternativa nem se corrige pé inválido.
