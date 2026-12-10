# Estágio 2.3 — J2a: alcance e preflight de salto

B6 continua independente e obrigatório antes da integração ativa. O J1 já
aprovado conserva sua interface, 20–100 u, 12 ticks de voo, 30 ticks totais.
J2a reutiliza a mesma IK e todos os gates de J1, com gravidade fixa de 1800
u/s². Não altera temperamento, marcha, Runtime, relógios nem configuração.

O comprimento do corpo (sem patas) é 164 u: prosoma x=+45, abdômen
centrado em x=-66, raio longitudinal 53. O probe testa 20, 40, 70, 100,
164, 246, 328, 492, 656 e 820 u em headings 0 e 90 graus, com 12, 15,
18, 21, 24, 27 e 30 ticks de voo. São 140 candidatos. Cada substep é
avaliado a 960 Hz. Preparação e recuperação permanecem em 100 ms, impulso
e amortecimento em 50 ms cada. Duração total = 0,3 + tempo de voo.

Os candidatos longos são **diagnósticos**, não novas promessas de alcance.
Por exemplo, a trajetória smoothstep traseira exige velocidade de pico
aproximada de 1,5 D / (T_voo+0,05) em XY; com o teto de 900 u/s e voo
máximo de 0,5 s, 330 u é um teto necessário aproximado, não suficiente.
Aumentar o alcance depois exige redesenhar a trajetória aérea e avaliar
novas taxas, altura e extensão, em vez de desligar verificações.

A preflight estática exige mesmo segmento visível de um trilho, centro
na zona segura, cápsulas completas dentro da tela, e endpoints compatíveis
com alcance planar. Janelas aqui são guias 2D, não obstáculos volumétricos.
A prévia de pouso utiliza uma cópia descartável da simulação parada,
compara âncoras inicial/final e heading e checa violações planares, reserva
8 u e envelope. Não avança os relógios nem usa o transporte de superfícies
como substituto de um salto real. A execução ativa, revalidação do mundo,
propagação de eventos e reentrada no navegador ficam para J2b.

## Execução

```bash
cargo fmt --all
bash tools/run_stage23_j2a_checks.sh
```

Resultados em artifacts/stage23-j2a-*/replay/range.csv e rejected.log.
Um replay por distância e heading aceitos, escolhido pelo menor tempo de
voo dentre os candidatos aprovados. Todas as rejeições ficam registradas;
rejeitar candidatos extremos não reprova o diagnóstico. Os oito controles
J1 devem passar, todos os candidatos devem ser classificados e o replay
selecionado deve ser determinístico. Não promover automaticamente perfis.

O teste de compatibilidade de pouso é offline e não é certificação do
Runtime aéreo. A amostragem não prova ausência de colisões contínuas,
estabilidade dinâmica, forças ou viabilidade energética.
