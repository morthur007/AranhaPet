# Naturalidade — intervenção 1

Base auditada: `328d4485`. Os motores científicos A5/A6/ES não foram alterados.

- Um tick físico de 240 Hz nas três espécies, sem `clock_scale`.
- Tetos funcionais provisórios 2,4 / 5,8 / 1,8 BL/s, com limites laterais e de ré.
  Não são limites biológicos nem substitutos dos certificados de pesquisa.
- Cadência limitada a 14 / 18 / 8 Hz nominais; geometria de cada swing continua
  validada. Pequena diferenciação de curva por pata e postura corporal com IK.
- A viúva gira para orientar o corpo; boca e fiandeira seguem a guinada.
  A topologia de 16 fios e o modelo de presas verticais são legados e não foram
  corrigidos nesta etapa. A reconstrução da teia pertence à intervenção 2.
- Salto nivelado com duração calculada da distância, gravidade e ângulo de
  lançamento; limite funcional 0,97 m/s informado pela referência de Nabawy
  et al. (2018), não um limite universal. Bote da Trochosa tem janela de 0,24 s.
- Replays contínuos 60 Hz, interpolação de apresentação enquanto reproduz,
  poses Rust exatas no modo diagnóstico/pausa, detalhes gráficos aproximados.
- Sem treinamento neural ou novas dependências.

## Verificar

```sh
cargo fmt --all
bash tools/run_naturalidade_i1_checks.sh
```

O runner preserva resultados e logs mesmo quando um teste falha. Não se deve
considerar a intervenção aprovada apenas pela geração de HTML. Compare as
três marchas, as curvas, a frenagem, a repartida, o salto, o bote e a orientação
na tecelagem, em modo natural e diagnóstico. Não relaxar IK/colisão para atingir
velocidades de laboratório. Os tempos antigos de fisiologia, as presas e a
persistência não foram reformulados. Replays longos a 60 Hz ocupam mais espaço.

Testes de captura anteriores continuam a exigir alimentação efetiva, embora
seus limites numéricos de velocidade e duração não sejam mais os mesmos. A
nova calibração é candidata: qualquer falha deve ser analisada antes de avançar.

O arquivo `metrics.tsv` mede deslocamento, velocidade, guinada, cadência por
contatos completos, variação de altura e deslizamento de apoio no roteiro
de marcha. Cadências dos replays de 60 Hz têm resolução temporal menor;
use as séries nativas da marcha a 240 Hz para calibração. Eventos que
ocorrem entre amostras da vida contínua ainda podem faltar no replay.

## Correção I1.1

O ensaio Fedora mostrou perda periódica de velocidade da Phidippus (276,14
contra 295,20 u/s a 75%) e bloqueio da viúva depois do sétimo fio. O alvo
corporal do trajeto 6 -> 2 ficou dentro da margem inflada do obstáculo.
A passagem longitudinal nominal da Phidippus passa de 42 para 38 u, mantendo
velocidade, alcance e gate de 95%. A viúva testa orientações alternativas de
contato sem deslocar a ancoragem; ausência de rota deixa de ser silêncio.
A janela de visitantes do laboratório começa na chegada ao hub. Asserções
preservam captura, reparo, alimentação, estados finais e causalidade, sem
exigir que uma presa só chegue depois do reparo de outro fio. A mecânica de
seda ainda é a legada. Não há alteração nos tempos fisiológicos, no limite de
180 s do ensaio, na anatomia ou nos certificados A5/A6. A calibração requer
nova execução Rust antes de ser aprovada.
