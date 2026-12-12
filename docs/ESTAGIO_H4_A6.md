# H4 A6 — biblioteca de marchas e transições

## Fonte congelada

Os nove pontos schema 2 são cópias integrais dos `a5-selected.ron`
da execução `stage24-h4-a5-speed-i09Hz4` (HEAD
`362659707a0cf33f04bc930ced78a7efa84a29df`, alterações A5 locais).
A scorecard original contém nove pontos, `sampled_points=PASS` e
`target_speeds=PASS`. Os três SHA256 coincidem com o manifesto original.
Não se executa novamente a otimização nem se altera o perfil funcional
histórico. A biblioteca é de pesquisa, ainda não é integrada à produção.

| Espécie | Creep BL/s | Walk BL/s | Run BL/s |
| --- | ---: | ---: | ---: |
| Phidippus regius | 0.09 | 0.54 | 2.4 |
| Trochosa ruricola | 0.09 | 0.75 | 3.0 |
| Latrodectus occidentalis | 0.06 | 0.36 | 1.5 |

Os três perfis usam o limite de desaceleração de cinco ticks a partir
de Run e o perfil experimental de taxa A5 (1800 u/s, 1440 graus/s).
Nenhuma margem geométrica ou limite de aceleração é alterado.

## Máquina de transição

O loader reconstitui `Probe`, janelas e relógio A4 a partir do RON,
comparando o stroke e a fase com a evidência armazenada. A6 executa
uma única simulação por espécie. As seis arestas dirigidas são testadas
em quatro etapas de interpolação, sem alterar âncoras, trajetórias de
swings ativos, tempos de lift pendentes ou histórico de contatos.
O próximo slot de grupo mantém a distância restante proporcional ao
novo ciclo. A mudança candidata só é aceita com próximo frame,
swing e Stop certificados pelo mesmo auditor 3D. Uma falha de troca
mantém o último estado e certificado; a busca é limitada no tempo.

A sequência inclui Stop assíncrono e restart a partir dos contatos
reais em Creep, Walk e Run, repouso de 12 ticks e Stop final.
Gates: 4 etapas por aresta, velocidade final dentro de 5%, pelo menos
dois ciclos de contato em regime por pata (quatro transições), 95%
de tracking em regime, zero imobilidade involuntária em regime,
no máximo três ticks consecutivos sem movimento durante transições,
no máximo 5% de reserve stops, e auditoria de aceleração/frenagem,
contatos e colisões. O runner valida as 18 arestas e 9 restarts.
A certificação é de caminhos amostrados: não prova todo o contínuo
de parâmetros, nem todas as fases de entrada. O A7 trata curvas,
perseguição, interceptação e integração com habilidades terrestres.

```bash
cargo fmt --all
bash tools/run_stage24_h4_a6_checks.sh
```

O índice HTML existente mostra a trajetória completa de cada espécie.
A scorecard `a6-scorecard.tsv` e os relatórios `a6-transitions.tsv`,
`governor.tsv` e `governor-rejections.tsv` discriminam as transições.
