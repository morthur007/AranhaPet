# H4 A6 — integração da A5 R3

A biblioteca histórica `species/gaits/a6` (schema 2, 60 Hz) permanece intacta. Os três Runs R3 originais ficam em `species/gaits/a6-r3` com SHA256 e proveniência de arquivo/trace. Schema 3 ainda não é autorizado no runtime normal.

A6 usa um relógio fixo por espécie em todo o estado vivo: 120 Hz para Phidippus e Latrodectus; 240 Hz para Trochosa. Creep e Walk mantêm velocidades históricas. Como `blend_walk_from` exige limites e relógio iguais, as três marchas usam o perfil de limites do Run: aceleração máxima comum, frenagem comum, velocidade máxima do pé, taxa máxima dos segmentos e swing mínimo comuns. O Run original não é otimizado novamente; é reconstruído e recertificado. Creep/Walk são replanejados a partir das sementes antigas e recertificados; se necessário, somente esses dois pontos passam por busca limitada. Os novos certificados completos ficam nos artefatos, não substituem automaticamente a biblioteca histórica.

| Espécie | Hz | Creep | Walk | Run (BL/s) | Swing mínimo | Fator |
|---|---:|---:|---:|---:|---:|---:|
| Phidippus regius | 120 | 0.09 | 0.54 | 3.4 | 4 ticks | 4x |
| Trochosa ruricola | 240 | 0.09 | 0.75 | 13.8 | 3 ticks | 10x |
| Latrodectus occidentalis | 120 | 0.06 | 0.36 | 5.22 | 4 ticks | 4x |

O executor A6 existente testa seis arestas dirigidas, quatro blends especulativos por aresta, três Stops/restarts durante swing e um Stop final, sem recriar o estado. Orçamentos em ticks que representavam duração passam a escalar com Hz; os limites de alcance, colisão, suporte e ancoragem são mantidos. O endpoint R3 exige velocidade exata (tolerância numérica), não apenas 95% da velocidade pedida. O percentual de frames rastreados permanece 95% no dwell.

Executar `cargo fmt --all` e `bash tools/run_stage24_h4_a6_r3.sh all`. Cada espécie também é executável separadamente. O runner preserva os logs, biblioteca reconstruída, replays e scorecard mesmo em falhas dinâmicas. `run_trace_identical=NO` sinaliza diferença de bytes do trace de origem (por exemplo, toolchain); o Rust ainda exige as métricas de recertificação iguais e o relatório exige gates físicos. A promoção definitiva depende dos três resultados aprovados, incluindo todas as transições; nenhum PASS de A5 substitui uma prova de transição.

Esta é uma integração experimental: não há certificação de toda a faixa contínua nem de operação em runtime a 60 Hz, nem de acelerações específicas de Creep/Walk de 200 ms. A aceleração comum é um teto, não uma afirmação de dinâmica muscular. Os testes normais da workspace continuam pertinentes antes de promover para produção.
