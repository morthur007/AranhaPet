# Intervenção 4.5 — Vida contínua

O habitat procedural tem três regiões ecológicas, uma por indivíduo, com
relógio comum. A papa-moscas e a aranha-lobo patrulham e caçam em solo.
Na região da viúva-negra, os insetos cruzam a altura da teia mesmo
enquanto ela tece, repara ou se afasta. O ciclo de atividade altera
o momento das travessias. Uma semente permite repetir as condições.

| Pressão | Consequência |
| --- | --- |
| Presas em janelas finitas | Oportunidades podem passar enquanto a aranha repousa, procura água ou lida com outra presa. A presa retida pode se soltar antes de ser envolvida. |
| Esforço e água com recarga | Percorrer o terreno, fabricar seda e atacar têm custo. Beber exige avistar ou lembrar a fonte e ir até ela. A fonte demora a voltar a oferecer uma dose. |
| Fome, desidratação e exaustão críticas | A saúde cai com a intensidade do déficit. Condições favoráveis permitem recuperação parcial. Em saúde zero, a morte encerra a atividade daquele indivíduo. |
| Ausência prolongada de captura | A viúva pode desistir da localização e avaliar outro desenho, desde que ainda tenha seda suficiente para investir. |

A locomoção, os testes de contato e a memória de estratégias usam o mesmo
código dos ensaios anteriores. Na patrulha, a aranha vira antes de
acelerar para um novo ponto. Se uma oscilação prevista perder margem,
a marcha tenta replanejar a passada com o corpo imóvel e o outro
conjunto de quatro patas plantado. A comida vem de capturas verificadas no
motor. O relógio, a condição fisiológica, a saúde, a mortalidade,
a contagem de refeições, a recarga da água, os marcos visitados e a
experiência individual são salvos em RON. A retomada recria os corpos,
as presas em trânsito e a teia. Uma tentativa que estava em andamento
começa do zero, com os custos fisiológicos já consumidos preservados.
As regiões têm suas próprias presas e fontes e, neste habitat, as
aranhas não interagem fisicamente entre si.

## Executar

```sh
cargo run --locked --release -p spider-bridge --example procedural_life -- out/vida 120 --replay
cargo run --locked --release -p spider-bridge --example procedural_life -- out/vida-retomada 120 --resume out/vida/individuals.ron
```

A opção `--prey-spacing 3` triplica o intervalo médio entre passagens.
`--no-prey` e `--no-water` retiram cada recurso para ensaios de privação.
Os tempos são de laboratório e aceleram processos para facilitar
a avaliação do comportamento.

```sh
tools/run_procedural_life_checks.sh
```

O runner verifica locomoção de caça, memória, teia, morte e retomada.
Abra `out/intervencao4.5/index.html` para ver os replays 3D e os TSVs.
A saúde, as refeições e a causa de morte aparecem no próprio replay.

## Ensaios reproduzíveis

| Espécie | Refeições em 120 s com recursos | Morte sem presas, com água | Desfecho em 125 s com presas raras |
| --- | ---: | ---: | --- |
| Papa-moscas | 3 | 55,2 s | Viva, 3 refeições |
| Aranha-lobo | 3 | 47,8 s | Viva, 3 refeições |
| Viúva-negra | 2 | 95,4 s | Morte por inanição aos 95,0 s, sem refeição |

A escassez completa e a escassez parcial foram simuladas com a semente
45. Na retomada após a escassez completa, as três mortes permaneceram
registradas e os indivíduos ficaram inativos.
