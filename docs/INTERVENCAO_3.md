# Intervenção 3 — Seda e caça passiva

A viúva-negra caminha no mundo XY e assenta os fios em Z = 0. Cada inseto
segue uma rota em um plano vertical XZ com Y fixo. Há rotas nos dois
sentidos do eixo Z. O inseto livre só pode afetar a teia no instante em
que atravessa Z = 0. O motor interpola o cruzamento entre dois ticks e
mede a distância do ponto de interseção aos fios intactos.

A aranha escolhe uma região onde cabem os apoios, transporta a seda entre
os pontos de ancoragem e monta uma armação externa e um anel adesivo
interno. Cada fio guarda comprimento, material, rigidez, tensão,
resistência, adesão e condição. A rigidez reduzida usa `E · A / L`.
Um impacto pode atravessar uma abertura, escapar da adesão, romper o fio
ou prender o inseto no plano da teia.

A vibração percorre o grafo de fios intactos até o centro. O trajeto da
vibração define seu atraso e atenuação. Quando recebe o sinal da ruptura,
a aranha recoloca o fio entre as ancoragens, consumindo seda da reserva.
Quando recebe o sinal da captura, aproxima-se da presa, imobiliza-a e se
alimenta. A topologia do roteiro e os coeficientes de seda são parâmetros
de laboratório.

## Ensaio reproduzível

1. A viúva constrói 16 fios.
2. A mosca atravessa o plano fora da teia.
3. O grilo cruza um fio adesivo, rompe-o e escapa.
4. A viúva recebe o sinal da ruptura e repara o fio.
5. A formiga cruza outro fio, fica retida em Z = 0 e é consumida.

```sh
tools/run_procedural_web_checks.sh
```

Abra `out/intervencao3/latrodectus-teia.html`. A linha pontilhada mostra
a rota vertical do inseto, o painel mostra o sinal da coordenada Z e os
atalhos pulam para tecelagem, espera, reparo e captura. O TSV registra os
eventos da simulação em ordem, e o JSONL contém as poses e a geometria
dos fios amostradas a aproximadamente 120 quadros por segundo.
