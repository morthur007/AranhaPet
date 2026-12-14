# Intervenção 4.1 — Percepção por espécie

A camada sensorial entrega estimativas ao controlador procedural de caça e à
resposta da viúva-negra. Os dados do mundo continuam disponíveis para as
verificações físicas de contato. A decisão de se aproximar ou atacar usa os
dados percebidos. A Intervenção 4.2 fica reservada para os estados internos.

| Espécie | Alcance periférico | Alcance de inspeção | Alcance máximo de vibração terrestre | Memória de presa |
| --- | ---: | ---: | ---: | ---: |
| *Phidippus regius* | 5,5 BL | 3,4 BL | 1,9 BL | 1,70 s |
| *Trochosa ruricola* | 4,8 BL | 2,6 BL | 4,0 BL | 1,45 s |
| *Latrodectus occidentalis* | 1,4 BL | 0,75 BL | 1,6 BL | 1,10 s |

BL é o comprimento corporal. Os parâmetros são ajustes funcionais do
simulador. As faixas de vibração são tetos, e a amplitude ainda precisa
superar o limiar da espécie depois da atenuação com a distância.

- **Visão periférica.** Indica uma região aproximada para orientar o corpo.
  A leitura não contém classe, altura nem velocidade.
- **Inspeção.** Exige que o alvo esteja dentro de um cone mais estreito,
  ao alcance e sem oclusão na amostra. Informa classe, altura e velocidade
  estimadas em células de resolução finita.
- **Vibração terrestre.** Amostra um pulso local e estima distância e setor
  angular. A aranha-lobo detecta pulsos mais fracos e mais distantes.
- **Vibração da teia.** A viúva recebe o pulso depois que ele percorre os fios
  até o centro. A região de origem é estimada em faixas ao longo do fio.
  O ponto exato de ruptura ou captura continua no modelo físico.
- **Memória.** A posição lembrada fica congelada após a perda do sinal. A
  confiança cai e a incerteza cresce até a estimativa expirar. A identidade
  de uma inspeção anterior permanece disponível até expirar, separada de
  uma eventual leitura periférica nova. Pontos visitados e ancoragens
  atingidas vão para a memória espacial.

## Verificação

```sh
cargo test --locked -p spider-brain --test senses
tools/run_procedural_hunt_checks.sh out/intervencao4.1/caca
tools/run_procedural_web_checks.sh out/intervencao4.1/teia
```

Os testes verificam a mudança de visão periférica para inspeção, o efeito
da oclusão, a expiração da memória, a diferença entre as espécies diante
de um pulso e a localização aproximada pela teia. Os ensaios de caça e
teia também exercitam a integração com as ações procedurais.

No replay, a opção **Percepção** mostra a região estimada em ciano e a
última posição lembrada em roxo tracejado. As pequenas cruzes indicam
marcos espaciais lembrados. A presa desenhada mostra sua posição no
mundo, para que a diferença entre posição real e estimada possa ser
inspecionada.
