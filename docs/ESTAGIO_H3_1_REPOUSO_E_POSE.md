# H3.1 — Repouso e primeira calibração da pose corporal

Base: `338826f434d07c0e97d5e05916a7fc2c376fb895`. R3: dynamic, fmt, static, trace_test, visual, tests PASS; Clippy `needless_update` na última variante. O patch remove apenas o update redundante. O fechamento formal depende do novo Clippy.

R3: b-first-15 (18 u A, 15 u B, primeiro B, previsão de swing, 0,38 s máximo), 5/5; caminhada 0,27 BL/s, passada média 0,148663636 BL, reserva L4 15,1122 u, reserva geral 9,58187 u. b-first-12 também 5/5, passada 0,14856818 BL e reserva geral 11,9766 u. Mantemos a seleção R3 para isolar a pose; a alternativa permanece disponível para futura calibração de marcha.

## Experimento

`bash tools/run_stage24_h31_checks.sh`: três espécies × três ganhos de pose (0; 0,5; 1) × cinco cenários. Repouso de 1800 ticks (30 s), Creep, Walk e giros de ambos os sentidos como H2.4. Mantém os limiares, velocidades e geometria R3. A variante rígida é o controle. Exigimos controle aprovado e pelo menos uma variante não rígida aprovada por espécie; preferimos ganho menor se ambos passarem. Não é avaliação automática da qualidade visual.

Pose experimental: bob de até 0,01 L, pitch até 1,5°, roll até 2° com sinal de grupo, proporcional à altura efetiva do swing (quatro patas, normalizada pelo h_max), ganho por variante. Resposta de primeira ordem com constante de tempo 0,08 s, determinística e sem relógio de animação separado. Não representa força, torque, distribuição de massa medida nem um modelo dinâmico validado. A pose anterior é toda a memória do filtro, inclusive nas previsões. Retorno neutro com snap de 1e-8 exclusivamente na convergência; não termina a cauda de Stop até a pose estabilizar. Sem alteração nas âncoras. Abdômen solidário ao prosoma nesta etapa. COM conserva hipótese anterior z local = 0; projeta a pose real.

IK, clearance, suporte e corpo/solo/limites da tela são avaliados na pose efetiva. Inversa de yaw/pitch/roll, altura do elipsoide projetada no eixo vertical, discos conservadores para volumes projetados. Sem redução das reservas 8/6 u; não há aprovação de marcha ou corrida em produção. Preserva-se o caminho rígido para regressões R2/R3. A previsão continua amostrada em 60 Hz, não prova contínua entre ticks. A calibração corporal não constitui licença para aumento de passada. H3.2: varrer lookahead, thresholds e cadência em conjunto; depois avaliar defasagem de patas, usando suporte real, não ruído decorativo.

## Artifacts

`index.html` por espécie e comparação rigid/soft/expressive; `motion-calibration/summary.tsv` com passada média, velocidade, alcance, bob, pitch e roll; `selected.txt`; registros T (altura/pitch/roll) para frames efetivos e especulativos. HTML usa mesma rotação do Rust. Replays são gerados mesmo se dynamic falhar. O gate H3 completo ainda exige giros maiores, deslocamento com curva, parada e aproximação a alvos de headings diversos.

Referência qualitativa (não calibração das espécies): Weihmann (2013), PLOS ONE 8:e65788, doi:10.1371/journal.pone.0065788, relação entre frequência de passada e oscilações de corpo; Biancardi et al. (2011), Journal of Arachnology 39:84–91, relação de frequência e passada com velocidade. Valores de ganho são hipóteses de engenharia.
