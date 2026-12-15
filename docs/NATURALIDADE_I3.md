# I3 — Habitat compartilhado e persistente

A entrada funcional passa a ser `procedural_world`. `procedural_life` continua
como laboratório histórico de sessões independentes, incluindo Latrodectus.
Nada do motor certificado, da marcha I1 ou da seda I2 é excluído.

## Autoridade e escala

O habitat possui 200 × 140 mm, duas aranhas (11,7 e 11,6 mm segundo os
arquivos de morfologia dos espécimes) e uma população de até 18 insetos.
Os rigs permanecem normalizados internamente em unidades canônicas.
A conversão da posição, velocidade, altitude, tamanho e arena é feita
na fronteira do controlador; segundos não mudam de escala.

Cada inseto tem ID estável e uma única atualização a 240 Hz.
A população começa e se renova por RNG independente do terreno e das
decisões de caça. As duas aranhas percebem a mesma população, com
incerteza e oclusão. Cada tentativa reserva um alvo; a reserva não
congela, move ou captura a presa. Só a habilidade existente pode
confirmar contato. A seleção exclusiva evita disputas concorrentes
durante saltos, mas também simplifica competição por um mesmo alvo.
A prioridade de reserva alterna a cada tick.

O desvio entre aranhas usa raios corporais conservadores e corredores
de salto; não é uma auditoria de colisões entre todas as patas.
A água é uma fonte única, com estoque de uma dose e recarga comum.
A morte é terminal. Sem recursos, não existe respawn de aranha,
refeição artificial ou redução automática do custo para salvar o agente.

## Comportamento e aprendizado

A seleção de caça usa a evidência sensorial e uma utilidade simples de
fome, confiança, energia, medo e fadiga. Exploração escolhe regiões
acessíveis pela distância e tempo desde a última visita. Conhecimento
de água exige observação. As habilidades e experiência contextuais
existentes são reutilizadas. As presas têm tamanhos e velocidades
físicas provisórias e valores nutricionais diferentes.

A taxa metabólica funcional é 0,12 da taxa de laboratório, incluindo
mortalidade. Não altera DT, corrida, salto, percepção ou alimentação.
É um ajuste de engenharia, não calibração metabólica biológica.

## Persistência

O checkpoint registra versão, configuração, tick e fingerprint do estado.
A retomada reexecuta deterministicamente desde a seed até o tick salvo,
verifica a fingerprint e mantém os relógios e estados intermediários,
inclusive RNG, memória, poses e ataques. Não é um snapshot binário
direto: a retomada custa tempo proporcional ao histórico. O limite
provisório é 3600 s e exige mesma versão/rig/ambiente numérico.
Mudanças externas interativas não são suportadas por esse formato.
O teste compara a continuação com a execução não interrompida.

## Validação

`bash tools/run_naturalidade_i3_checks.sh` executa fmt, clippy, testes
novos e históricos, três seeds sem trajetórias de captura preparadas,
escassez, retomada e replay. O gate exige pelo menos uma refeição
espontânea por espécie no conjunto de três seeds, conservação da
população, exploração, ausência de alimento sem presas, morte em
escassez e igualdade da retomada. Não é uma garantia de sobrevivência
nem certificação biológica. Logs são preservados em caso de falha.

`out/naturalidade-i3/world.html` mostra o habitat inteiro, em escala
física, sem skins. Os estados das patas são do Rust; a projeção top-down
e a interpolação são apenas apresentação.

## Limites deliberados

Latrodectus congelada como laboratório; novas espécies, reprodução,
interação social, camuflagem e skins ficam para depois. O motor de
desktop antigo não é substituído nesta intervenção: a entrada nova
é `procedural_world`. O formato de snapshot direto e persistência de
simulação por dias serão refinamentos futuros. A arena tem tamanho,
taxa de renovação de presas e parâmetros provisórios para avaliação.
