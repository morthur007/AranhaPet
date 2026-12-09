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


## Revisão final da navegação — evidência e condição de congelamento

Fonte: `stage3-fechamento-fedora43.tar.gz`, commit
`c41fdaf9ad249cbfdaa42d3c06c9d00dc04fe37e`, Rust 1.100.1, motor stride 10.

- Motor persistente: 1.170/1.170 casos aprovados. A grade densa ainda não
 foi executada nessa evidência. Candidato medido de 0,34 rad/s nos dois
 sentidos na grade pareada; o teto operacional permanece 0,30 rad/s.
- Quatro reprovações do world: `rail_corner_hard` e `rail_loop_window`,
 mais seus espelhos. Eficiência própria de translação respectivamente
 0,277718770 e 0,331063069 nos originais; folga mínima 9,191727 px.
- `rail_corner_smooth` chegou ao destino; transporte aprovado em 44 ticks;
 os três pares de fuzz de 10.000 ticks foram determinísticos. O status geral
 era FAIL. Não registrar congelamento a partir dessa execução.

### Intervenção candidata

O freio antigo descontava `vertex_tol` da distância ao vértice. Girar para
a tangente de saída antes de atingir o canto deixava um erro lateral de
vários pixels. O PP precisava recuperar esse erro com o limite angular de
baixa velocidade, produzindo marcha lenta após o giro. A revisão separa a
tolerância de captura de um vértice interior (até 0,05 px, nunca maior que
`vertex_tol`) da aproximação antiga nas bordas da zona segura. Reserva-se
um tick de deslocamento no freio existente, e limita-se o comando final à
distância do waypoint por dt. O ponto da rota não é modificado, o corpo
não é teleportado e o giro continua sob o controlador motor.

O início de uma nova volta, quando o suporte permanece o mesmo e a
projeção está dentro da tolerância, não deve criar um conector perpendicular
de reentrada. Para trilho de janela interior, visível e fechado, a
continuação é reancorada na projeção sem modificar pose, suporte ou
direção. Mantém-se o caminho original para mudanças reais de suporte,
conectores, bordas de tela e configurações sem motor.

Não foram alterados IK, parâmetros da marcha, `YawTable`, teto motor,
invariantes, metas de eficiência ou goldens. A intervenção é candidata
até a execução completa. Os novos testes de navegação verificam a chegada
ao vértice antes da guinada, ambos os sentidos, o caso de igualdade no
vértice e a continuidade de uma volta com erro transversal pequeno.

### Gate de congelamento

Na raiz do repositório, com o worktree limpo e todos os patches aplicados:

```bash
cargo fmt --all
# Revise e versione quaisquer ajustes de formatação antes de medir.
bash tools/run_stage3_closure.sh 1
```

Stride 1: 485 estados de entrada, 9 taxas, 2 sentidos e 216 casos adicionais
de amplitude/perfil, totalizando 8.946 casos do controlador. A grade
pareada de 3.990 casos e 390 transições permanece exploratória em stride 30;
o gate exige a faixa-alvo até 0,30, não aprovação das taxas exploratórias.

Além da aprovação Rust e das invariantes, o verificador independente exige
`translation_efficiency_own >= 0.8` nos quatro pares de cenários angulares,
estados finais Arrived nas metas conhecidas, zero violações nos relatórios,
cobertura dos espelhos e o oracle de transporte (44 ticks, 73,333333 px,
uma transferência e zero solturas). Falhas não são convertidas em PASS.

Somente após `status=PASS_DENSE_SAMPLED`, revisão do CSV e relatórios visuais
e confirmação do HEAD, registrar o congelamento com a referência do commit
testado. O resultado continua uma certificação amostral, não uma prova
matemática sobre todas as posturas, taxas contínuas ou mundos possíveis.
