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

## B4a-R — reavaliação do soak de 3600 s (seed 17)

TAR `stage4-b4a-r-fedora43.tar.gz`, HEAD da execução
`ca3795574361f2bc49cb59001753896871726ef1`. Seis traces completos, 216000
linhas cada, pareados internamente. O único motivo de reprovação do gate
independente foi A-B-A em transições Rest→Explore→Rest no início da quietude
programada (tick % 7200 == 6000). Generic: 56400; Bold: 20400, 99600, 164400;
Shy: 78000. Os dois braços têm os mesmos eventos. Não alterar a política
para satisfazer um falso positivo do verificador. A exceção só é aceita
na borda programada, em Ground/Rest/Hold/Goal::Hold, com QuietOrWorld e
sem reflexo. O relatório registra todos os ticks dessa exceção. Alternâncias
fora dessa condição continuam falhando. Reavaliação independente dos seis
CSVs aprovou os dois braços, sem executar novamente a mecânica. Dez testes
Python aprovados, incluindo regressões positivas e negativas.

Capturas por braço: Generic 6 (2 formigas, 4 moscas), Bold 1 (formiga), Shy
1 (mosca). Menor folga 8.127883347 u. Nenhum lançamento em nenhum braço;
uma tentativa rejeitada (Generic, tick 131975), sem débito. Portanto o soak
não exercitou o custo metabólico de salto; não inferir equivalência causal
entre custo zero e custo positivo. O próximo passo é investigação dirigida
à oportunidade de Strike/assentamento, em vez de aumentar pesos às cegas.

## Perfis de validação

    bash tools/run_brain_resume_checks.sh 120 17 1 quick
    bash tools/run_brain_resume_checks.sh 300 17 1 ablation
    bash tools/run_brain_resume_checks.sh 3600 17 1 full

`quick` é o padrão abaixo de 3600 s: só candidato, ainda com duas instâncias
por temperamento; testes Rust dirigidos, fmt, Clippy e gate Python. Em
120 s: 43.200 ticks reais (1/60 do ensaio original). `ablation` mantém os
mesmos testes dirigidos e ambos os braços. `full` exige 3600 s e suíte Rust
completa com 10.000 casos por propriedade, os dois braços e todos os gates.
O comando antigo de 3600 s continua equivalente a `full`. Nenhum perfil
curto emite o status de certificação completa. O runner constrói a sonda
uma vez, para em falhas iniciais, avalia o candidato antes de executar a
referência e não repete o teste J2d já incluído no workspace. O custo de
simulação por tick e as invariantes não foram alterados.

Para revalidar traces antigos sem simular novamente:

    python3 tools/check_brain_resume.py artifacts/stage4-resume-gpGcDp/zero 3600 17 0
    python3 tools/check_brain_resume.py artifacts/stage4-resume-gpGcDp/cost 3600 17 1

Os relatórios `review.json` serão recalculados; o status original do runner
continua histórico. Não reescrever metadata ou status do TAR certificado.
