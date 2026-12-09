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
