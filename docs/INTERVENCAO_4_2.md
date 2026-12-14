# Intervenção 4.2 — Necessidades internas

Os controladores procedurais atualizam as necessidades no tempo da
simulação. O esforço considera a translação e a guinada que o motor
realmente executou, mais o custo de ações como impulsão, bote e
tecelagem. Os coeficientes são ajustes funcionais do simulador.

| Estado | O que o altera |
| --- | --- |
| Fome | Sobe com o tempo e o esforço. Cai conforme a presa é consumida. |
| Energia | Cai com esforço e produção de seda. Sobe no repouso e durante a alimentação. |
| Fadiga | Sobe com o esforço. Cai no repouso. |
| Hidratação | Cai com o tempo e o esforço. A refeição repõe parte da água. |
| Curiosidade | Sobe durante a inatividade e cai após a primeira inspeção da presa. |
| Medo | Sobe por sinais de alerta, como a vibração de um fio rompido. Decai com o tempo. |
| Seda | A viúva consome comprimento real ao tecer ou reparar. Repõe lentamente ao descansar quando tem energia e água suficientes. |

A papa-moscas e a aranha-lobo adiam a caça abaixo de 38% de fome. Entram
em repouso abaixo de 30% de energia ou acima de 70% de fadiga. Retomam
a atividade com energia de pelo menos 48% e fadiga de no máximo 43%.
Medo alto ou hidratação muito baixa adiam o ataque. Curiosidade mais
baixa prolonga a observação antes de iniciar a caça. A viúva pode adiar
a construção ou o reparo até repor seda e adia a aproximação de uma presa
retida conforme fome e condição interna.

A reposição de água pela alimentação mantém a hidratação ligada à ecologia
atual. O modelo também aceita ingestão de água por API, para quando o mundo
oferecer uma fonte. A regra de seleção de ações desta etapa usa os estados
diretamente nos controladores existentes. A camada de estratégias e
experiência é o escopo da 4.3.

## Ensaios

```sh
tools/run_procedural_needs_checks.sh
```

Em `out/intervencao4.2/index.html`, o primeiro replay mostra uma aranha-lobo
que começa com 24% de energia e 76% de fadiga. Ela descansa antes de
perseguir o grilo e se alimenta depois da captura. O segundo replay
acompanha a reserva de seda, a reação ao rompimento, o reparo e a
alimentação da viúva-negra. Cada quadro inclui os valores usados pela
simulação no painel **Necessidades**.
