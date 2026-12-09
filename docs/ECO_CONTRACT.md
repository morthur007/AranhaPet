# B3 — ecossistema candidato

## Unidades e autoridade

`spider-eco` depende de core (vetores e PCG), serde e RON já presentes. Não importa o cérebro, o motor ou o world. Todos os pontos, tamanhos e velocidades da presa são físicos (px, px/s), persistentes independentemente da escala do animal. O registro dimensional marca valores físicos como P; tempos/taxas/contagens como I. `spider-bridge::eco_host` converte pontos e vetores via Scale. Não existe `px_per_u` em spider-brain.

`EcoSession` possui BrainHost e Eco. A cada tick:
1. Gera Habitat dos segmentos atualmente visíveis em tela. Observa boca e velocidade pré-tick da aranha.
2. Avança a ecologia exatamente uma vez; acrescenta estímulos próprios ao lote externo.
3. Executa BrainHost uma vez com o ack confirmado no tick anterior. O BrainHost continua verificando invariantes e usando Runtime persistente.
4. Se houver pedido, Eco verifica identidade, presença, condição comestível, tamanho e distância à boca pré-tick. A remoção é única; só uma captura confirmada gera ack no tick seguinte. IDs >= 2^32 são reservados; entradas externas não podem se passar por presa. Mudança de mundo suprime captura no BrainHost; habitat é reavaliado no próximo tick.
5. Falha é terminal; não reutilizar sessão parcialmente avançada.

## Regras iniciais (dados candidatos, não calibração)

Formiga: 6 px; anda a 6 px/s, afasta-se da boca a 22 px/s dentro de 65 px, refletindo nos limites do segmento. Ainda não atravessa junções. Mosca: 8 px; voa a 90 px/s até alvo de pouso sorteado, sem teleporte, permanece pousada de 3–12 s; decola se a velocidade de aproximação for >=35 px/s a até 22 px da boca. Pouso só em segmento visível. Em ausência de trilhos, voa para alvos na tela. Perda de apoio remove formiga e faz mosca decolar do ponto atual; transporte de presas por janelas e voo complexo ficam para depois. Cada tipo nasce a 0,05/s (crédito temporal) com teto 4. O PRNG independente escolhe destino, posição, sentido e permanência. A ecologia não toca patas ou velocidades da aranha. Captura usa a nutrição existente no Brain (Ant 0,15/Fly 0,08), não um bônus de utility.

`EcoSession` nesta rodada mantém Scale fixo; reconstrução/rescale atômico da sessão, persistência do estado ecológico e eventos de abertura de janelas não fazem parte deste piloto. O estado Eco é determinístico por seed, não serializável ainda. O movimento de presa em uma janela arrastada é tratado como perda de apoio, nunca teleporte artificial.

## Gates

Rodar `bash tools/run_brain_b3_checks.sh` em commit limpo. Primeiro regressão integral B2 (39 contratos + 12 B1, hashes Stage 2/3/3.1, A2.3, escala e fuzz). Depois 6 casos: 3 temperamentos × (1800 ticks de ant_pursuit com uma formiga viva e sem spawn adicional; 3600 ticks de ecologia autônoma a escala 0,4). Cada caso tem segunda execução lado a lado com mesma seed; compara decisões, frame report, controle, feedback, folga, eventos, estado exato das presas e drives; também estado serializado final do cérebro. 16.200 linhas de trace e 32.400 ticks do motor no total do piloto. A comparação de FrameReport usa PartialEq de f64 (não reivindicar igualdade de todos os bits de +0/-0).

Ant_pursuit exige captura e uso real de Run. Autônomo exige spawn dos dois tipos e pouso, sem exigir captura aleatória (a frequência será avaliada no soak). Todos exigem folga >=8 u, sem clamp, sem rejeição de rota ou captura, nutrição consistente e replay igual. Verificador Python exige população válida, IDs únicos, evidência espacial da captura, ausência de teleporte e contabilização de ack. `eco-summary.csv` contém frações por ação; os traces registram presas por ID, posições/velocidades e provas de captura.

Status `PASS_B3_ECO_PILOT_PENDING_SOAK` significa candidato aprovado apenas na amostra. B4: comparar MotorModel abstrato com chegadas reais, validar 1 h real/24 h abstrato, acrescentar janelas dinâmicas e calibração etológica antes de fechar Stage 4. Sem aprendizagem/habituação dinâmica nesta etapa. Não mudar parâmetros da marcha para melhorar caça.
