# I3.1 — interações interespecíficas

Base I3 aprovada sobre 4f3cc131. Phidippus e Trochosa não são mais somente obstáculos uma para a outra. A política distingue visão (posição aproximada, tamanho e orientação quando há detalhe), vibração (posição sem identidade/orientação precisa) e proximidade conservadora (reflexo de segurança, não sensor tátil calibrado). O estado social é atualizado antes dos motores, a partir das poses anteriores, e preserva memória curta e histerese.

- Fome moderada: afastamento; Phidippus mantém a orientação para o outro, recua ou salta quando a trajetória permite; Trochosa gira e corre. Sem rota, tentativa de exibição defensiva com elevação do par anterior validada por IK e suporte.
- Fome elevada: Phidippus pode espreitar com pausas e saltar em direção a um alvo percebido de costas, sem penetrar seu corpo; Trochosa pode investir sobre alvo favorável ou por vibração. A reação frontal/voo pode cancelar o ataque.
- A mordida é uma abstração de dano por contato de pata anterior com superfície corporal aproximada. Não há dinâmica literal das quelíceras, veneno, luta corporal tridimensional, imobilização garantida nem salto dorsal sobreposto. Dano é progressivo e pode ser interrompido; um contato real pode causar redução breve da velocidade de fuga. A alimentação de uma aranha morta por predação exige contato e consome uma reserva única, contabilizada separadamente dos insetos.
- Todas as constantes sociais são hipóteses de engenharia orientadas pela especificação do usuário, sem alegação de calibração biológica. O controlador é determinístico, sem resultados garantidos ou ajuste de fome para produzir mortes. Os cenários `--encounter` configuram apenas a condição inicial; as duas aranhas continuam autônomas.
- O checkpoint I3.1 é versão 2. A versão 1 não pode ser reconstruída sob uma política nova; permanece utilizável com o código anterior. O método de replay e seu limite de tempo não mudaram.
- O laboratório da viúva e os motores científicos ficam preservados. Sem skins, reprodução ou espécies novas.

## Validação
`bash tools/run_social_i31_checks.sh`. Testes unitários da decisão, contato mecânico isolado com alvo imóvel (somente teste), encontros autônomos, população, colisões corporais e retomada. Relatório de proximidade e duração do bloqueio mutuamente inconsciente. Não há obrigação de matar outra aranha em cenário livre. As métricas de predação são separadas das de alimentação por insetos; escassez pode incluir predação e não é um cenário sem qualquer alimento.
