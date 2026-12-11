# H2.4 — Primeiro rastreio dinâmico dos rigs

Base: `243322d5cd1663156bff1938b85eab1b45f5633d` (H2.3: fmt, profiles, clippy, tests; 363 testes Rust aprovados). Os oito blobs do diff validado coincidem com o checkpoint.

## Escopo

Diagnóstico offline do scheduler planar e IK de sete segmentos reais a 60 Hz. Cada espécie usa os comprimentos, raios, inserções, pés neutros, elipsoides e COM de H2.1b. O modelo corporal é rígido nesta triagem, com altura neutra constante, somente yaw; não há suspensão, dinâmica de forças ou certificação biológica. Os parâmetros de marcha (lookahead, swing, altura, limites de velocidade dos pés, cooldown) são os genéricos de referência; ainda não são calibrados por espécie. A aceleração única do core é o menor valor entre aceleração e frenagem H2.3. As metas de giro são limitadas a 0,10 rad/s neste rastreio; giro máximo e transições gerais são H3.

Cada um dos cinco cenários inicia em uma simulação nova: repouso 120 ticks, creep e walk 360 ticks cada, giro nos dois sentidos 360 ticks cada; seguido de recuperação com Stop por até 300 ticks. A caminhada usa metas H2.3, não Run. Não altera perfis, controlador genérico, disponibilidade das habilidades nem integração ecológica.

## Gates

- O `MotorController` real produz a proposta em clone. `MarginGuard` verifica o frame e a cauda planar de Stop em clone independente; alternativa diferente do pedido é rejeição diagnóstica, não sucesso. Não há avanço real depois de uma rejeição. Comparação dos estados e frames dos dois caminhos.
- IK limitado usa geometria anterior e limiares B6 (8 u alcance, 6 u folga cápsulas, limites angulares e taxa de segmentos originais). Contato real, âncoras, piso, velocidade dos pés, margem corporal e COM dentro do polígono real com >= 4 apoios, cápsulas e domínio contínuo. A exceção coxa/prosoma é a mesma de H2.1b. A cauda de Stop é planar; durante a recuperação real cada tick é também testado em 3D. Amostragem discreta, não prova contínua entre ticks.
- Repouso sem deslocamento, giro ou passos. Creep/walk >= 75% da distância nominal do comando sustentado e ao menos um passo. Giro >= 75% da rotação nominal no sentido pedido e ao menos um passo. Estado final assentado. Nenhum relaxamento de limites para obter PASS.
- `MotionMeter` H2.2 registra velocidades, frenagem, passos e cadência dos frames aceitos; em ensaio reprovado o TSV ainda guarda todos os frames aceitos e o candidato disponível.
- Cada cenário é independente: falha não cancela os demais; o runner sempre chama o gerador de HTML após o probe, mesmo que o probe falhe ao compilar/executar. `visual=PASS` significa geração das páginas, não aprovação do movimento. `NOT RUN`/`INCOMPLETE` são ausência de evidência, não PASS.

## Artifacts

Abra `artifacts/stage24-h24-*/index.html` ou cada `<species>/replay.html` (HTML autônomo, sem servidor, JS e dados incorporados). O seletor começa em walk. Vistas superior/lateral/oblíqua, câmera fixa ou seguindo o corpo, zoom, passo por tick, scrub, velocidade, pausa, último válido e ir à falha. Contatos verdes, swing âmbar; candidato rejeitado vermelho. IK limitado rejeitado: se o IK analítico produzir uma solução, apenas a exibe como diagnóstico tracejado (não admite ou altera o estado); sem solução, mostra raiz e alvo, não inventa juntas. A taxa e as medidas de um frame reprovado podem ser parciais. Se o motor não devolve frame, registro E conserva a tentativa e o erro e a página mostra a última postura disponível. Se não há frames (ex. compilação), a página informa NOT RUN.

`rig.tsv`: volumes e raios; `<scenario>.tsv`: F (frame/candidato), L (patas), E (tentativa sem frame espacial), S (resultado); `dynamic.log`: resultados e erro; `status.txt`: gates. `index.html`: comparação dos estados. `local-changes.patch`: diff rastreado (aplicar patch com --index para incluir novos arquivos).

## Execução

```bash
cargo fmt --all
bash tools/run_stage24_h24_checks.sh
```

Em caso de falha, não reduzir margens, não encurtar segmentos, não afinar raios e não liberar skills. Analisar as primeiras falhas e escolher calibrações explícitas em H2.4-R1 ou H3 conforme a causa. Mesmo com os 15 cenários aprovados, permanece a validação dinâmica amostrada de postura rígida, não certificação completa da marcha ou do giro, nem autorização de produção.

## R1 — Diagnóstico da reserva planar (sem calibração)

Primeiro ensaio: 9/15 cenários aprovados. As seis rejeições ocorreram em
Phidippus e Trochosa, em creep, walk e giro anti-horário, com oito pés em
apoio no candidato. A reserva planar de 8 u rejeitou a futura cauda de Stop
por aproximação de R3/R4 (por exemplo Phidippus walk: pedido no tick 25,
violação no tick 60, 7.964061060045 u). As cápsulas anatômicas do candidato
não violavam o limite de 6 u. Não se conclui daí que a cauda 3D seria segura.

O replay agora registra P (duas barras planares de cada pata) e G (menor
folga entre barras dos pares vizinhos), em cada frame. Em rejeições do
MarginGuard, um arquivo `<scenario>-stop-tail.tsv` contém o pedido exato
rejeitado seguido de Stop em clones, com a validação planar original a cada
passo, até a primeira rejeição ou o limite de 240 ticks. H identifica a
ramificação, Q a rejeição planar no frame; S=PREDICTED_REJECTION indica
previsão, nunca execução. Erros espaciais na ramificação são diagnósticos;
não interrompem a busca da rejeição planar. NOT_REPRODUCED indica que a
rejeição não foi reproduzida e exige investigação. Nenhuma postura dessa
ramificação é publicada, nem contabilizada pelo MotionMeter. No HTML,
"Ver previsão de parada" abre a ramificação; "Ir à falha" nela seleciona Q
ou o último frame disponível. A vista planar destaca as duas barras de
menor distância. Os limiares e os 15 ensaios originais não foram alterados;
R1 é exclusivamente um instrumento de diagnóstico.
