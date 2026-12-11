# H1 — Certificação amostral do mundo contínuo

Checkpoint certificado: `15c9617ebf196850311113e976ae74467c4db40c`
(branch `stage24-skills`). Base pré-revisão: `5368a65652df715f97e56280581843cc5bf841ad`.

Evidência: `stage24-h15-r1-resultados-fedora43.tar.gz`,
`artifacts/stage24-h15-dJp4PD/`. Fedora 43, rustc/cargo 1.100.1.
Runner: `bash tools/run_stage24_h15_checks.sh 3600 17`.

O relatório registrou cinco arquivos modificados. Os blobs remotos do
checkpoint certificado coincidem com os cinco hashes pós-diff abreviados
registrados no `local-changes.patch`:

| Arquivo | Blob |
|---|---|
| `crates/spider-bridge/examples/h1_continuous_soak.rs` | `3b201d8` |
| `crates/spider-bridge/src/free_runtime.rs` | `2ce19ac` |
| `crates/spider-bridge/tests/free_runtime.rs` | `13d7165` |
| `crates/spider-runtime/src/margin.rs` | `d5cd865` |
| `crates/spider-world/src/free_navigation.rs` | `c25e3f0` |

Todos os gates passaram: fmt, clippy, tests (341), mechanical, jump_compat,
pilot e visual. Cada temperamento executou 216.000 ticks em dois sistemas
pareados, total de 1.296.000 ticks; nenhuma intervenção de margem, Brake,
Hold de segurança, rejeição, divergência, ou problema do audit espacial.

| Temperamento | Capturas / ACKs | Pousos | Hash | P99 máximo do par (ms) |
|---|---:|---:|---|---:|
| generic | 7 / 7 | 1137 | `23f56614c99c095b` | 1.446874 |
| bold | 6 / 6 | 1164 | `67a45d52835f30cf` | 1.222776 |
| shy | 9 / 9 | 1136 | `923616fc296292d5` | 1.411584 |

Folga espacial mínima observada 10.871699909 u; margem mínima de alcance
9.846157947 u. Máximo tempo individual 2.648879 ms.

Walk e Run: 100% de eficiência de cruzeiro, frenagem 5.25 e 109.45 u.
Círculos CW/CCW: erro 1.044408 u; acompanhamento móvel 300/300 ticks,
erro final 5.575346 u; quatro fronteiras: erro 3.275001341 u.
J1/J2: compatibilidade geométrica offline, não salto ativo contínuo.

Estado: `H1_APPROVED` no escopo amostral declarado, não uma prova universal.
Não alterar os arquivos/goldens de referência para fazer novos perfis passar.
