# Intervenção 4.3 — Estratégias inatas e experiência

Cada espécie começa com duas alternativas para uma oportunidade que já
consegue perceber e executar. Uma escolha chama as habilidades
procedurais das etapas anteriores.

| Espécie | Estratégia inata preferida | Alternativa |
| --- | --- | --- |
| Papa-moscas | Saltar quando encontra uma janela de ataque | Aproximar-se mais antes de saltar |
| Aranha-lobo | Antecipar a posição da presa para o bote | Reduzir a distância antes do bote |
| Viúva-negra | Responder rapidamente ao sinal de captura | Aproximar-se com cautela |

A seleção compara utilidades calculadas a partir da probabilidade
estimada de sucesso, do benefício esperado, do custo, da fome, da
energia, da fadiga, do medo e da confiança sensorial. Estratégias pouco
testadas ganham um bônus de exploração maior quando há curiosidade.
Os valores são parâmetros de laboratório.

A memória associa a oportunidade à estratégia. Uma inspeção pode
identificar a classe da presa. Quando a classe está incerta, o episódio
entra no contexto de presa desconhecida. O contexto de captura na teia
tem seu próprio histórico. Cada estimativa começa com quatro
observações inatas equivalentes. Um sucesso ou uma falha real acrescenta
uma observação a esse contexto. O benefício vem da alimentação, e o
custo é acumulado a partir do tempo e do esforço durante a tentativa.

A experiência pertence a um indivíduo. O ensaio passa essa memória
entre repetições da mesma situação, restabelecendo as condições iniciais
do cenário para permitir comparação. O custo também é calculado para as
tentativas que falham ou são abandonadas pelo controlador.

## Reproduzir

```sh
tools/run_procedural_experience_checks.sh
```

Abra `out/intervencao4.3/index.html`. O painel **Decisão e experiência**
mostra as alternativas, a estimativa de sucesso e a utilidade no momento
da escolha, além do resultado registrado. Os TSVs incluem três
tentativas por espécie. A memória é passada em execução, e a
persistência em disco fica no escopo da 4.5.

Os testes verificam que observar ou avaliar uma alternativa não a conta
como executada, que uma falha muda a preferência no contexto em que
ocorreu e que uma captura procedural modifica a avaliação do ensaio
seguinte.
