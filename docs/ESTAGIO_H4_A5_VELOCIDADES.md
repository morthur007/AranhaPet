# H4 A5 — recalibração de velocidade terrestre (experimento separado)

O A5 de referência aprovou os nove pontos. Os alvos H2.3 eram hipóteses
de engenharia, não velocidades medidas. Em regime, o Run de Phidippus,
Trochosa e Latrodectus teve, respectivamente, 0,300, 0,56594 e 0,555 BL
por ciclo, e 3,00, 2,16 e 0,81 Hz. Os picos de pé de Trochosa nos traces
Walk/Run ficaram em aproximadamente 897 u/s (limite histórico 900).

Referências para motivação, não limites individuais: Ward & Humphreys
1981 (doi:10.1242/jeb.92.1.305); Boehm, Schultz & Clemente 2021
(doi:10.1007/s00359-021-01468-4), que cita 4–16 Hz para as duas
licósidas do estudo de 1981; Prenter et al. 2010 (PMCID: PMC2998518),
3,98 cm/s em Jacksonoides queenslandica. Não são medições de sprint de
todos os três indivíduos/sexos dos rigs.

## Execução

O runner A5 histórico e os RON funcionais não mudam por padrão.
O novo modo exige escolha explícita do perfil:

```
ARANHAPET_H4_A5_SPEED_PROFILE=expanded bash tools/run_stage24_h4_a5_checks.sh
```

`strict` testa a mesma escada com os limites históricos de taxa.
`expanded` é uma hipótese experimental fixa, não uma flexibilização
automática após falha: 1800 u/s para pé, 1440 graus/s para mudança de
orientação de segmento (duas vezes os limites genéricos de engenharia).
Em ambos, duração mínima de swing de 4 ticks a 60 Hz (66,67 ms) e
desaceleração independente de cinco ticks no alvo Run (ou override
explícito de BRAKE_TICKS). A aceleração original é mantida. Os limites
geométricos, articulares em ângulo, suporte, não deslizamento, alcance
de 8 u, folga de 6 u e auditoria 3D de todos os Stops e swings permanecem.
A expansão de taxas precisa de validação temporal de alta resolução
antes de uma alegação de realismo mecânico absoluto. Não é uma medida
biológica ou alteração no runtime de produção.

| Espécie | Creep | Walk (escada descendente) | Run (escada descendente) |
|---|---:|---|---|
| Phidippus | 0.09 | 0.54, 0.45, 0.36 | 2.40, 1.80, 1.35 |
| Trochosa | 0.09 | 0.75, 0.60, 0.45 | 3.00, 2.44, 1.80 |
| Latrodectus | 0.06 | 0.36, 0.30, 0.24 | 1.50, 1.125, 0.90 |

Todas as velocidades em BL/s. Cada ponto é otimizado e certificado
na velocidade exata. A primeira aprovação encerra a escada; pontos
inferiores ainda são mais rápidos que o A5 histórico. DERATED nunca
é TARGET_PASS. Ausência de ponto não é aprovação. No novo Walk/Run,
o filtro de amplitude permite 75% do ciclo de referência (contra 95%
no A5 histórico), para permitir aumento de cadência sem micro-passos;
a função de custo ainda favorece comprimento de ciclo. Creep conserva
a exigência de 95%. O piso absoluto quando não há referência continua
60% do stroke de referência.

Os presets da bateria nova usam schema 2 e registram o perfil de taxa.
O futuro A6 deve carregar explicitamente esse perfil e certificar
transições; não deve carregar schema 2 como schema 1 ou misturar
taxas de diferentes perfis sem nova qualificação.

`a5-speed-attempts.tsv` guarda cada tentativa e caminho;
`a5-speed-scorecard.tsv` mede velocidade, frequência e picos dos
pés/segmentos de todos os traces selecionados. O gate independente
verifica a escada, as taxas declaradas e a velocidade realmente
observada. Os replays rejeitados continuam disponíveis no HTML.
`target_speeds` só passa quando os nove alvos primários passam.
