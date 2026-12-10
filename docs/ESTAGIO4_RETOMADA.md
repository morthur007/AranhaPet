# Estágio 4 — retomada B4a após J2d

Base: `ea5fe6ef0baa02af991114ce72d7fbc2c901eb19`, branch
`stage22-biomechanics`. O relatório J2d anterior era HEAD + patch local;
a correção final está consolidada neste commit. Não substituir a referência
planar nem reabrir as certificações B6/J2d sem evidência de regressão.

## Hipótese e intervenção

O relatório de retorno registra 5 capturas espontâneas em 648000 ticks
terrestres (0/1/4) e nenhuma captura ecológica espontânea por bote no
piloto J2d. Não há evidência para ajustar FOV, raio, spawn ou pesos ainda.
O primeiro passo é decompor oportunidade perceptiva, seleção de Hunt,
Strike, veto do salto, pouso e captura. As contagens perceptivas vêm dos
tracks atualizados no tick real; presas já removidas da percepção durante Eat
não contam. `eligible` significa percebida, comestível e de tamanho aceito,
não necessariamente alcançável por rota. `routed_prey` conta IDs elegíveis
com candidato no cache real de rota (não é uma consulta nova); zero durante
a execução do salto, exceto no tick de lançamento. O escore Hunt é o último escore
calculado pela política (pode estar em cache por seis ticks). `JumpGate`
registra o primeiro veto real, não todos os vetos possíveis; filtrar por
Hunt/Strike ao analisar a ausência de bote.

O custo experimental de propulsão é adicional ao metabolismo por tick:

    debit = seconds * rates.energy_move * preload_energy / (0.5 * v_run^2)

`preload_energy` é a energia elástica específica do preflight, em u²/s².
`seconds=1` é hipótese de engenharia, não calibração biológica; `0` mantém
J2d. Um salto aprovado não pode consumir a reserva abaixo de 0.25 no instante
inicial. Não é uma garantia de reserva após toda a ação: metabolismo basal
continua. Rejeições não cobram; cobrança única após primeiro tick aceito.
A busca de preflight permanece síncrona e não é alterada. O saldo do ledger
é telemetria da sessão, não um novo formato de persistência do Brain.

## Protocolo

Executar 120 s primeiro e 3600 s depois. Para cada coeficiente 0 e candidato
(1 por padrão), três temperamentos e réplica exata por seed. Mesmo mundo fixo,
mesma seed, fome natural, sem presas introduzidas; cursor em posições fixas
em uma janela de 2 s a cada 120 s, quietude periódica. Sem vibração forçada
no tick zero. Até 240 ticks adicionais só para drenar salto/captura pendente.
A comparação de coeficientes é uma ablação, não exige que tenham o mesmo
comportamento. Nenhuma captura aleatória é exigida no ensaio curto. No de uma
hora mantêm-se os critérios de B4a: pelo menos uma captura por perfil, fome
saturada <=50%, ação dominante <=90%, ciclo de presas, watchdog e A-B-A.
Os gates físicos separam chão e salto, sem aplicar teto de velocidade
terrestre durante voo; as 16 amostras são as validadas por JumpRuntime.
`postjump_associations` conta captura do mesmo ID em até 120 ticks após
pouso de Hunt, não prova causalidade. Ausência de salto espontâneo é métrica,
não motivo para inventar um ataque.

O runner não reexecuta os 970300 ticks de B6 nem recalibra MotorModel
planar. Executa suíte Rust completa e J2d específico, depois o soak novo.
O gate Python verifica os traces, mas não substitui as invariantes internas
nem revisão humana. P99 e pico são diagnósticos. O modelo abstrato de 24h,
calibração da utility e aprendizado ficam pendentes de evidência da nova
base. As sessões não alteram janela nem escala; os testes J2d preservam a
política de snapshot diferido.

    bash tools/run_brain_resume_checks.sh 120 17 1
    bash tools/run_brain_resume_checks.sh 3600 17 1

Resultados completos, inclusive falhas, ficam em artifacts/stage4-resume-*.
