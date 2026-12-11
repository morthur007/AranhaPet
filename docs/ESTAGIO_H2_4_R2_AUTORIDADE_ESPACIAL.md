# H2.4-R2 — Autoridade espacial nas espécies experimentais

Base: `f423cdfba513902e55e032e529f8b1abb49c7a53` (H2.4-R1).

## Evidência e decisão

R1: 9/15 cenários passaram. Os seis bloqueios iniciais da papa-mosca e da
aranha-lobo são vetos da folga entre as cadeias virtuais R3/R4, não da
anatomia de sete segmentos. Por exemplo, na caminhada da papa-mosca, o
pedido do tick 25 foi rejeitado pela cauda Stop no tick 60: folga virtual
7.964061060045 u, folga entre cápsulas 3D 10.723076923076924 u, reserva de
alcance 14.633225514798895 u, folga corporal 4.294648575162567 u. Isso não
certifica o restante da caminhada nem exclui falhas espaciais posteriores.

## Escopo

Somente o exemplo offline `research_motion_probe` muda. O clone do
`SpeciesConfig` usado pelo exemplo deixa a lista de pares virtuais vazia,
o que elimina as verificações internas de cruzamento e folga dos dois
segmentos. A configuração original preserva os pares para telemetria.
Não se altera a construção histórica, o core, o MarginGuard legado, o
FreeRuntime certificado, as tabelas, as anatomias ou o scheduler.

A cinemática planar continua sendo um proxy de planejamento dos apoios.
São mantidos os invariantes do scheduler (inclusive o suporte conservador
em torno da origem do prosoma, alcance do proxy, âncora, velocidade e
cooldown); o COM anatômico também é testado separadamente. A restrição de
suporte pela origem pode ser excessivamente conservadora: fica explícita
como `scheduler` e não como colisão. A fronteira usa o centro e pés reais,
não o cotovelo virtual. As cápsulas anatômicas devem caber na tela.

O candidato exato é calculado em clones. O mesmo avaliador de sete
segmentos usado no tick real valida cada tick da cauda Stop (até 240), com
continuidade de IK e velocidades em relação à postura anterior da própria
cauda. Uma falha ou timeout reprova o candidato inteiro; não se tenta um
comando reduzido, não se publica uma postura futura, não se avança o
estado real. O primeiro frame e a sequência futura que realmente causou
a falha são registrados, sem uma segunda simulação diagnóstica. Limites
anteriores de 6 u entre cápsulas, 8 u de alcance, ângulos, velocidade de
segmento e demais gates espaciais permanecem. Não há prova contínua entre
amostras, dinâmica de suspensão, nem certificação de força/torque; o gate
corporal ainda usa a exceção intencional da primeira coxa e a verificação
de piso de H2.4. Colisões entre segmentos da mesma pata não são um novo
gate neste incremento.

## Replays e testes

`P` e `G` continuam mostrando a cadeia virtual e a menor folga histórica,
sem autoridade. `C` registra o par de cápsulas anatômicas mais próximo e
sua folga, calculada pelo mesmo avaliador. `Q` indica o erro da previsão
espacial; `E` registra a ausência de novo frame em erro de motor ou
amostragem/timeout. A vista 3D mostra o par em conflito quando aplicável,
sem pintar todas as patas de vermelho em uma rejeição antecipatória.

O teste de regressão recria o tick 25 e observa a antiga falha no tick 60
como telemetria, sem reduzir limites. Também aumenta somente no teste a
reserva de alcance para 16 u: o candidato passa, mas uma amostra futura
falha. As duas previsões não devem alterar simulação ou motor de origem.
O ensaio de IK inalcançável continua verificando o registro da geometria
rejeitada. O runner reexecuta os mesmos 15 cenários e todos os gates
legados; gera HTML mesmo se o ensaio dinâmico falhar.

```
cargo fmt --all
bash tools/run_stage24_h24_checks.sh
xdg-open "$(ls -td artifacts/stage24-h24-r2-* | head -n1)/index.html"
```

A carga computacional da previsão espacial aumenta; a aprovação deste
ensaio offline não significa que a operação caiba no orçamento de 60 Hz.
Qualquer reprovação subsequente deve ser investigada pela categoria do
novo gate, sem reduzir limiares. RUN, calibração de passada, suspensão e
admissão no runtime permanecem pendentes.
