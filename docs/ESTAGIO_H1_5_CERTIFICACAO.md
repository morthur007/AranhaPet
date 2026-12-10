# H1.5 — fechamento amostral do mundo contínuo

Base: `stage24-skills`, `58ba8d1f53780ef107890eb5be0a2f1d8afe014f`.
O relatório H1.4 confirma 330 testes Rust aprovados, Rustfmt e Clippy,
cinco testes de integração e um de política espacial. Captura controlada
no tick de decisão 46, ACK no tick seguinte; par de janelas idêntico em
549 ticks (`af398164c967967f`); piloto natural de 600 ticks sem captura.
H1.4 aprovado; H1.5 aguarda execução e revisão dos dados abaixo.

## Escopo

Não alterar espécies, parâmetros da marcha, limites, temperamentos, escala,
relógios, hashes históricos, autoridade de captura ou gerador ecológico.
O caminho ativo contínuo continua exclusivamente terrestre. `check_world`
legado mantém a restrição de trilho; `check_continuous_world` compartilha as
mesmas verificações físicas e retira somente a restrição topológica. A
validação adicional cobre os pés dos endpoints e todos os centros amostrados.
J1/J2 são testados offline, incluindo a rejeição de preload/aterrissagem fora
do domínio. Nenhum salto ativo ou nova faixa de alcance é certificado aqui.
A margem de corpo B6 de 119 u continua restrita à anatomia de referência.
A reconstrução do salto, o handoff temporal e sua integração com a caça
contínua ficam para H5.

## Matriz mecânica

- Suite H1.2 (oito rumos, retarget, curva curta, borda e Hold).
- Círculo completo horário e anti-horário, Creep 15 u/s, 0,05 rad/s,
  fechamento <30 u e comprimento >1700 u. Ângulo integrado do corpo real.
- Alvo móvel a 6 u/s, atualizado a 10 Hz; pelo menos 240 dos últimos 300
  ticks a até 12 u; após parar o alvo, chegada com tolerância de 6 u.
- Walk e Run em linha reta: eficiência de velocidade de cruzeiro >=80%,
  seguida de Stop real. Distância de frenagem limitada por v²/(2a)+v*dt.
- Quatro bordas, alvo 2 u dentro do domínio; chegada estabilizada.
- Zero violações, saída do domínio, teleporte, clocks divergentes ou Hold
  inesperado. A reserva planar e as verificações espaciais continuam ativas.
- Suite workspace anterior, com `PROPTEST_CASES=10000`, sem renovar goldens.

## Piloto integrado

`generic`, `bold`, `shy`: pares idênticos, mesma seed 17, taxas originais de
nascimento, drives iniciais originais, hora 12 e sem estímulos externos.
A única diferença é o lote sintético de eventos de janela (mover, redimensionar,
fechar) de um membro. 216.000 ticks por membro em 3600 s, total 1.296.000
nominais; admite um tick final para ACK pendente. As execuções não contam
como seis amostras independentes: são três experimentos pareados.

Cada tick compara decisão, pose 2D/3D, comando motor, feedback, eventos,
prey, memória, drives, métricas do guard e audit. Exige provas de captura
física e ACK correspondente; rejeita solicitações não confirmadas, clocks
inconsistentes, falhas físicas, latch inesperado e discrepâncias pareadas.
Nenhuma recuperação automática oculta uma falha. O erro grava os últimos
120 ticks disponíveis, sem modificar parâmetros para obter aprovação.

`*-coverage.csv` contém amostras por segundo e capturas; `*-summary.txt`
contém totais, hashes, quantis em ms (P50/P95/P99/máximo, ambos os membros).
O cronômetro mede `ContinuousSession::tick` em release, excluindo gravação
e comparação do experimento. Meta proposta P99 <=8 ms; orçamento de 60 Hz
16,67 ms. Esses são indicadores para revisão, não garantias de tempo real
nem prova de deadline para todos os ticks. Capture, Hunt, Strike, percurso,
visitas e pousos são cobertura ecológica. Ausência de captura espontânea
é explicitada para diagnóstico antes do fechamento, não confundida com
falha mecânica. A captura controlada segue coberta pela suíte H1.4.

## Replay

`*-visual.jsonl`: primeiros 120 s de cada piloto, amostras dos joints reais
comprometidos a 10 Hz e presas em XY. `replay.html` é autônomo, abre sem
servidor e tem seleção de perfil, play/pause e scrub. A posição dos segmentos
vem da simulação; apenas o contorno corporal desenhado é esquemático.
Não é um novo visualizador de produção ou simulação física.

## Uso e interpretação

```bash
cargo fmt --all
bash tools/run_stage24_h15_checks.sh 120 17  # diagnóstico opcional
bash tools/run_stage24_h15_checks.sh 3600 17 # execução de fechamento
```

`H1_5_DIAGNOSTIC_ONLY`: duração inferior à matriz completa.
`H1_5_REVIEW_REQUIRED`: falha de execução ou algum gate estrito.
`H1_5_SAMPLED_PENDING_REVIEW`: todos os gates estritos executados, revisar
cobertura, desempenho e evidência visual; não equivale a certificação formal.
H1 só é encerrado depois da revisão desses resultados. H2 começa então com
perfis anatômicos/capacidades, sem importar mudanças experimentais do B4b.
