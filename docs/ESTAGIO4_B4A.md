# B4a — Soak real e calibração de primitivas motoras

Base c8d1bfab082dca5673a84134f398173cca8bd7cb; B3: 39/39 B2, 6/6 ecologia
pareada, folga mínima 8.837475526 u. A regressão completa parou no FABRIK
(see FABRIK_B3_REGRESSION.md); não promover B3 antes do novo gate integral.

Sessões livres de 60 s do TAR: Generic Explore 70.5%, Rest 11.17%, Hunt 9%;
Bold Explore 81.17%, Rest 0%, Hunt 9%; Shy Explore 67.83%, Rest 28.83%,
Hunt 0%. Nenhuma captura espontânea em qualquer uma delas. A caça controlada
à formiga capturou uma presa em cada temperamento, velocidade máxima 200 u/s.
Esses dados não justificam reajustar pesos antes de medir exposição longa.

## Soak real

O exemplo `eco_soak` utiliza EcoSession, BrainHost, Runtime e as invariantes
existentes em cada tick. Não altera a política, não injeta presas controladas,
não força fome inicial, não confirma captura fora da autoridade EcoSession.
Mundo fixo com dois trilhos de janela conectados; escala 0.4; seed do cérebro
17, PRNG da ecologia em stream independente. Varredura de cursor em posições
absolutas a cada 120s e janelas de quietude periódicas. Sem mudanças de janela
neste protocolo (a cobertura dinâmica continua nos testes do runtime).
Uma sessão por temperamento, 216000 ticks cada, repetida lado a lado com
comparação exata de decisões, frames, feedback, eventos, presas, drives,
tracks e visitas, mais estado RON final. Se houver captura no último tick,
um tick adicional permitido drena o reconhecimento; ambos ficam no trace.

Gates: toda a regressão B3/Etapa A, zero rejeições, clamps, divergências e
violações, folga >=8, v<=200, população máxima, deslocamento de corpo e presa,
contabilidade de fome e captura única, drives/scores em [0,1]. Sem A-B-A
não reflexo dentro de 120 ticks. Watchdog: numa janela móvel de 120s, se
>=90% dos ticks solicitam locomoção e o deslocamento total <6 u, reprova.
Uma sessão inteira também exige pelo menos uma captura espontânea, fome
>=0.99 por no máximo 50% do tempo, nenhuma ação >90% e nascimento dos dois
tipos de presa e pouso. Esses são critérios iniciais de engenharia, não
parâmetros biológicos estabelecidos; relatar falhas e calibrar com evidência.
O relatório registra distribuição de ações, repouso físico, maior intervalo
sem alimento, distância, folga e populações. Os CSVs integrais são grandes;
compactá-los no TAR, não truncá-los. O teste de escala usa um roteiro canônico
idêntico de caça através das fronteiras 0.2, 0.4 e 1.0 e exige decisões,
frames e persistência iguais. Não confundir esse teste com ecologia em
pixels fixos, que deve mudar de comportamento sob crescimento.

## Modelo motor experimental

`MotorModel` interpola **tempos observados**, sem extrapolar. Não comanda
motor nem cria limites de segurança. `motor_model_probe` mede no Runtime
real primitivas independentes a partir de repouso: reta 50..800 u de 50 em
50 u e Face horário/anti-horário 15..165 graus de 15 em 15 e 179 graus,
nas três paces. Exclui 180 da comparação direcional por ambiguidade do sinal
em pi; meia-volta foi ensaiada na Etapa A. Mede chegada e repouso assentado,
com margem de 8 u e checagens físicas, sem alterar tabelas certificadas.
120 pontos de calibração e 111 pontos intercalados de teste fora da amostra;
o gate independente refaz a interpolação e exige erro relativo <=5% em
ambos os tempos, em cada ponto de teste. Não promover se houver falha.

Ainda não é o MotorModel completo para soak abstrato de 24 horas: faltam
composição e calibração de vértices, entradas em movimento, replanejamento,
feedback por tick, captura e custo de transição. O gate distingue explicitamente
primitivas e modelo integrado. Não simular 24h usando teleporte nem declarar
certificação a partir de tempos estimados sem diferencial correspondente.

## Execução

Depois de aplicar, formatar e commitar:

    bash tools/run_brain_b4_checks.sh 60
    bash tools/run_brain_b4_checks.sh 3600 17

A versão de 60 s é diagnóstica e jamais aprova B4a. O runner sempre preserva
logs e resultados, inclusive prefixos de traces reprovados, e só retorna
PASS_B4A_REAL_SOAK_AND_PRIMITIVES_PENDING_ABSTRACT_24H se todos os gates
passarem durante uma hora. A suíte não substitui revisão visual do etograma.
