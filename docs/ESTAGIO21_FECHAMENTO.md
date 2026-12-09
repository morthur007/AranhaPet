# Fechamento do Estágio 2.1 e integração candidata ao Estágio 3

## Evidência de entrada

Fonte: `stage21-revisao-fedora43.tar.gz`, commit
`1fd9047a4ac9f5e4f557a5778aaccd011b2fdad7`, stride 30, Rust 1.100.1.

- Strict e precise: 378/378 aprovados até 0,30 rad/s (21 entradas,
  9 taxas, 2 sentidos); 630/630 pares com trajetórias iguais.
- Transições: 90/90 até 0,30 rad/s; os resultados acima disso são exploratórios.
- Preparação precisa eliminou os erros residuais de 0,266666667 e 0,15 px.
- 0,40 rad/s não atende a margem de 8 px; 0,50 rad/s já viola 6 px.
- Fmt, Clippy e testes do core passaram; o teste de eficiência do canto duro
  no world permaneceu vermelho. Não declarar o Estágio 3 congelado.

## Contrato

Preservar o golden Stage 2 v2, as tolerâncias e o scheduler de caminhada.
A configuração candidata de giro estacionário não autoriza guinada em movimento.
A grade discreta não prova uma faixa contínua; validar também comandos variáveis,
ângulos curtos, giros longos, cancelamento, reversão e retomada.

Executar a sondagem densa (`bash tools/run_stage21_checks.sh 1`) para amostrar
cada duração inteira de 60 a 180 ticks. A grade adiciona 0,32/0,34/0,36/0,38,
sem promover automaticamente nenhum desses valores. A meta permanece 0,30.

## Integração candidata e gate final

`species/motor/generic.ron` habilita o controlador somente para a espécie
`generic`. Remover/renomear esse arquivo desabilita a integração e preserva
os comandos legados do navegador. `species/yaw/generic.ron` continua igual;
limites de curvas não recebem o teto estacionário. O motor, não o navegador,
seleciona grupos e executa preparação, giro e recuperação. Nenhum `frame_delta`
novo é introduzido, nem muda a cinemática de apoio.

A prioridade estrita é aplicada ao primeiro swing. A preparação e recuperação
usam o mesmo tolerância de home precisa da sondagem. Em reversão, o motor
primeiro recupera e só depois aplica o novo sentido. Um tick rotacional que
retorna violação é rejeitado atomicamente; não há fallback silencioso.
A integração testa alinhamento ao alvo PP em repouso quando a curvatura
imporia baixa velocidade; não altera a fórmula do Pure Pursuit. O giro de
alinhamento usa o erro angular restante limitado por 0,30 rad/s e pelo dt,
sem overshoot. Esses novos caminhos ainda exigem validação no Fedora.

A eficiência total mantém todo o tempo ativo, incluindo preparação e
recuperação. Na eficiência translacional, excluímos somente yaw estacionário
e preparação/recuperação estacionárias, sem `frame_delta`. A frenagem e
qualquer deslocamento continuam na métrica. `stationary_turn_seconds` continua
medindo yaw; `stationary_motor_overhead_seconds` registra o custo adicional.
Eventos de giro não são criados por um tick `Turning` de ângulo zero.

### Oracle de transporte

`switch_carried` começa em y=700, com a junção em y=800. O movimento de janela
é 100/60 px por tick e precede a integração própria. Com `max_accel=180`,
`v_cruise=45`, depois de 43 ticks próprios são 27 px de marcha. No 44º delta,
a posição anterior ao próximo passo próprio é y=800,333333333; o corpo já
alcançou a junção. 44 deltas somam 73,333333333 px. O mínimo antigo de 74,5
exigia transportar o corpo por um tick adicional depois de atingir a junção.
A fixture passa a refletir a previsão discreta e ganha uma regressão exata
(44 ticks, distância, troca única, zero solturas); não se muda o limite de
folga, o mecanismo de transferência ou a tolerância geométrica.

### Execução

`bash tools/run_stage3_closure.sh 10` roda a sondagem intermediária, a grade
pareada exploratória com stride 30, fmt, Clippy, testes, os cenários com
espelhos, fuzz por seed e relatórios visuais. `bash tools/run_stage3_closure.sh 1`
executa a sondagem densa do controlador real: 485 posturas/velocidades de
aproximação, 9 taxas, 2 sentidos, mais 216 ensaios de amplitude/perfil.
Inclui 1°, 15°, 45°, 90°, 180° e 360°, taxa constante ou alternada, em três
posturas representativas. Uma reprovação é preservada no CSV e bloqueia o gate.
Não há promoção automática dos candidatos >0,30.

`PASS_DENSE_SAMPLED` significa todos os gates executados passaram em amostras
explícitas, não uma prova de segurança contínua; é condição necessária para
revisão de congelamento. Se a integração falhar, não modificar goldens nem
reduzir o contrato de eficiência ou margem física. Inspecionar o primeiro
caso reprovado, o estado motor e os relatórios. O motor ainda não tem uma
marcha rotacional de pivô dedicada, nem certificado de curvas arbitrárias.
