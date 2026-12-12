# H4 A3b — governador preventivo de referência

## Base
A3a validado no Fedora `stage24-h4-a3a-shPnsq`, sobre a0862385 + local-changes.patch. Pontos rápidos: Phidippus 0.7425 BL/s, Trochosa 1.22 BL/s, Latrodectus 0.45 BL/s. A meta 0.90 BL/s de Phidippus permanece não certificada.

## Contrato
- O módulo puro `speed_governor` propõe comandos não negativos abaixo do pedido e do teto; o integrador de Body é o único que modifica a velocidade. O filtro radial considera contatos pendentes, tempo restante dos swings, cooldown, limites interno/externo e margem conservadora de 10 u. A previsão de prazo é relativa à primeira oportunidade possível, não a garantia de levantamento.
- A ordem de preferência considera primeiro violações nominais do limite de 8 u, depois ameaças à margem conservadora de 10 u, e por fim velocidade. Nenhuma margem analítica substitui a auditoria 3D.
- O executor opt-in em `research_motion_probe` faz cada proposta em clones, exige frame válido, Stop integral admissível e previsão de swing válida. Um plano de swing só é reutilizado com o mesmo comando e o frame/phase previstos. Mudanças de comando descartam somente os eventos futuros não executados.
- Cada estado aceito conserva uma prova de Stop. Se não houver comando positivo admissível, executa o próximo frame da prova anterior, incluindo os edits de A2b. O mesmo vale para Stop explícito. Não congela o corpo nem modifica os pés apoiados. A2b e os gates antigos permanecem intactos.
- Esta é a implementação de referência no motor de pesquisa, não admissão de produção nem otimização do custo de preflight. Uma margem conservadora menor que 10 u é registrada; pode ser aceita exclusivamente se os gates físicos passarem.

## Experimento
Reproduz a configuração rápida certificada em A3a (reserva de planejamento 10 u e janela de amplitude conferida). Executa aceleração, Run→Walk, Walk→Run, Stop assíncrono, repouso por 12 ticks e restart→Stop com a outra tetrada ativa. O mesmo perfil de colocação rápida é usado durante todas as transições; a biblioteca e interpolação de perfis ainda pertencem a A6.

Para cada segmento de movimento: distância efetiva >=85% da referência cinemática limitada ao teto e pelo menos metade dos ticks após 90 ticks de aquecimento dentro de ±5% da velocidade admissível. Globalmente: zero violações físicas, velocidade real dentro do teto, aceleração respeitada, no máximo três ticks consecutivos de velocidade zero não solicitada, no máximo 1% desses ticks, e intervenções RESERVE_STOP em no máximo 5% dos ticks ativos. Estes limites são novos critérios de engenharia, sujeitos à avaliação dos replays, não dados biológicos. Os limites de 8 u/6 u e todos os gates espaciais e de contato continuam inalterados.

## Execução
`cargo fmt --all` e `bash tools/run_stage24_h4_a3b_checks.sh`. O runner não reexecuta a matriz A2b nem busca novamente os pontos A3a. `a3b-summary.tsv`, `governor.tsv`, `governor-segments.tsv`, `governor-rejections.tsv` e `walk.tsv` registram a evidência. A aprovação é amostrada; curvas, fase compartilhada, otimização de ciclos e integração de produção ainda não estão certificadas.
