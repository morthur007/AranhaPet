# Intervenção 4.4 — Aprendizado por espécie

A política da 4.3 continua usando as habilidades procedurais. Cada escolha
pondera sucesso, benefício, custo, necessidades e confiança sensorial.
O aprendizado muda qual alternativa a aranha prefere e usa resultados da
simulação para atualizar a memória do indivíduo.

| Espécie | Decisão | Resultado que atualiza a memória |
| --- | --- | --- |
| Papa-moscas | Salto direto ou aproximação adicional. Uma inspeção pode rever a decisão para a classe identificada. O alcance de disparo considera a velocidade de afastamento, a precisão da leitura, a altura e o espaço para o salto. | Alimentação, escape ou abandono. O custo da aproximação é mantido se a presa for identificada mais tarde. |
| Aranha-lobo | Interceptação antecipada ou perseguição mais próxima. Ao perder o rastro, varre o último avistamento ou procura perto de um marco visitado. Sem marco acessível, a busca cautelosa começa a meio caminho. | Alimentação para a caça. Redetecção ou fim do tempo de busca para a procura, em memória própria. |
| Viúva-negra | Teia ampla ou compacta em outro local, com perímetro de suporte e anel adesivo menores. | Sinal de captura ou ausência depois da janela de observação. O custo considera tempo, esforço, seda usada e reparo. A reação à presa mantém seu próprio histórico. |

Os locais de teia são candidatos do laboratório, validados pela geometria
e pelas rotas disponíveis. A busca da aranha-lobo usa o último sinal, a
incerteza do ponto e marcos que ela visitou. O ensaio de busca interrompe
e devolve a pista ao campo sensorial para reproduzir perda e redetecção.

## Reproduzir

```sh
tools/run_species_learning_checks.sh
```

Abra `out/intervencao4.4/index.html` para comparar os dois primeiros
ensaios por espécie no visualizador. Os TSVs registram os três ensaios
e as quantidades de seda por material. Cada repetição recria o cenário
e recebe a experiência do mesmo indivíduo. A persistência entre
execuções e a integração ao mundo contínuo entram na 4.5.

Nos três ensaios com as mesmas pistas, a viúva-negra começou com a teia
ampla, experimentou a compacta e voltou a escolhê-la. Ambas capturaram
presa. A compacta deslocou o centro de (0, 0) para (30, 18) u e usou
aproximadamente 15% menos seda instalada neste cenário. Essa comparação
mede o conjunto local e desenho. A contribuição de cada fator ainda
precisa de ensaios com múltiplas distribuições de presas.
