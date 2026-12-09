# B4 — raízes anatômicas compactas e preflight motor

B3 bounded110 é controle, não candidato anatômico final. O hip planar L1
(90,-42), por exemplo, estava fora do elipsoide gráfico (45,38,23).
O novo rig usa x = 27,9,-9,-27 e y = ±0.96*38*sqrt(1-(x/45)^2), z=0.
Quatro raízes por lado, dentro da superfície do cefalotórax, sem alterar
as âncoras dos pés ou o alcance canônico. A direção proximal passa a usar
a raiz real. Comprimentos rígidos são recalibrados por par de patas.

| Perfil | externas | intermediárias |
|---|---:|---:|
| bounded110 (controle) | 187 | 187 |
| compact145-110 | 246.5 | 187 |
| compact150-115 | 255 | 195.5 |
| compact155-120 | 263.5 | 204 |

As dimensões são experimentais, não morfometria de espécie. As outras
partes do corpo continuam provisórias. Colisões leg-leg são testadas em
cápsulas; contato com cefalotórax/abdômen, auto-colisão dentro da mesma
pata e volume corporal completo ainda não estão certificados. Os quadris
virtuais continuam exclusivos do planejador planar legado.

## Gate

```
cargo fmt --all
bash tools/run_stage22_b4_checks.sh 10000 curve-cw
```

26 casos por perfil (B3 completos, incluindo duas curvas e fuzz Walk/Run).
Dois observadores independentes por perfil. Compara estados corporais,
contatos, hash/métricas planares e verifica raízes, comprimentos, posição
da ponta, limites articulares e métricas de B2/B3. O perfil mais curto que
passa em todos os casos é selecionado **para revisão**, não promovido.
Um resultado sem candidato aprovado conserva a referência e os logs.
Visualização: viewer/index.html. Requer o fix do relógio do viewer B3
(já entregue separadamente); não se altera o template neste pacote.

## Preflight

`spatial_guard::guarded_step` é um protótipo para motor independente,
com clones transacionais e auditoria. Tenta o comando, depois Stop se
necessário, sempre partindo do estado anterior. Se ambos falham, não
commita nada. Não está acoplado ao Runtime, à navegação ou à ecologia;
não é um planejador de passos e não garante que uma sequência de ticks
admissíveis preserve a viabilidade futura. Testes forçam falha de
alcance, recuperação por orientação alternativa e rollback/frenagem.

Próximo: selecionar e revisar visualmente o rig, testar preflight em
sequências reais, integrar de forma preventiva ao planejador e tratar
rejeição sem deadlock/deriva de relógio. Recertificar antes da promoção.
