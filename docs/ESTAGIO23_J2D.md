# J2d — autonomia experimental do salto

J2c fornece o motor 960 Hz e o handoff do pouso. J2d oferece a opção
`brain_host::jump_behavior::JumpBrainHost` sobre um `BrainHost` espacial
novo, e `eco_host::jumping::JumpEcoSession`. O `BrainHost` e o `EcoSession`
convencionais continuam disponíveis. Não há alteração de parâmetros B6,
configuração de anatomia, molas, atrito, navegação ou ecologia.

## Contrato

- O cérebro continua selecionando `Hunt`/`Flee`/`Freeze`/etc. A opção motora
  só refina `GoTo` já escolhido, em linha reta para frente, com motor
  parado. Para `Hunt`, exige `Strike`, mosca pousada e estacionária do alvo
  selecionado, e standoff da boca compatível. Para `Flee`, exige reflexo e
  objetivo Run; percorre no máximo 100 u na direção do objetivo. Os limites
  são 20–100 u, tolerância 5 u, energia mínima 0,25 e intervalo de 120 ticks
  entre tentativas. São escolhas iniciais experimentais, não novas medidas.
- Preflight integral em cópia descartável. Se falhar, mantém o comando
  terrestre e registra a rejeição. Não força corrida, salto ou presa.
- O relógio do cérebro e da ecologia avança uma vez por tick; percepção usa
  a posição e velocidade reais. Enquanto saltando, nenhuma nova marcha ou
  captura é executada. As reações das presas continuam ativas. Em particular
  a mosca pode decolar e frustrar um bote; não existe captura garantida.
- Capture permission=false impede solicitação e pending nutrition no próprio
  cérebro, inclusive no tick final do salto. Após pouso, captura exige uma
  nova avaliação real da boca e confirmação Eco, seguida de ack no tick seguinte.
- Alterações de janela ficam na fila J2c, com liberação de apoio quando
  necessário; retornam à transação B6 depois do pouso. Não há colisão
  contínua com janelas em movimento. Se o processamento falhar, a sessão
  para explicitamente, tal como a sessão B6.
- A marcha usa exatamente as rotinas `decide_ground` e `finish_ground`
  extraídas do tick B6. O handoff devolve o estado pousado do JumpRuntime,
  sem construir nova simulação. Auditoria terrestre e evidência de salto
  permanecem separadas. `ground_host()` não expõe o snapshot obsoleto em voo.

## Validação

Rodar `cargo fmt --all`, `cargo test --locked -p spider-bridge --test jump_behavior`,
`bash tools/run_stage23_j2d_checks.sh 120`. A suíte inclui uma presa estática
(controlada, ack explícito), reação de uma mosca Eco real, captura Eco real
sem salto, fuga selecionada pelo cérebro e mudanças diferidas, comparação
B6 sem salto e energia insuficiente. O piloto pareado usa os três temperamentos,
prey spawn natural e um estímulo externo de vibração inicial, sem forçar
hunger/objetivos. Exige ao menos um pouso no conjunto dos três pilotos, mas não
exige captura espontânea em apenas 120 s. O teste positivo
controlado e a rejeição de captura aérea são gates separados. `pilot.csv` inclui
tempo médio/pico, tentativas, saltos, capturas e ticks; `*-ticks.csv` registra
cada decisão. A aprovação desse piloto é amostral; a capacidade de salto
em ambientes arbitrários, captura aérea e otimização da busca síncrona são
trabalhos posteriores. A opção não deve substituir automaticamente B6 até
que os resultados sejam revisados.
