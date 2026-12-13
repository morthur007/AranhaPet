# H4 A7.1 — admissibilidade de curvas

A6-R5 encerrou 18 transições e 9 retomadas, sem redução de velocidade ou paradas involuntárias. As bibliotecas completas de três pontos por espécie são congeladas em `species/gaits/a7/`, diretamente de `a6-library.ron` dos três resultados aprovados. Não há reotimização.

Primeira intervenção: medir a admissão de trajetórias curvas com o scheduler atual (o relógio por distância só é ativo em linha reta). Cada cenário inicia com o preset reconstruído, acelera em linha reta, percorre dois ciclos, entra na curva durante swing, executa arco de ao menos 30 graus e três ciclos, e termina com Stop assíncrono, ou sai em linha reta por dois ciclos antes do Stop. Os dois sentidos são independentes. A taxa angular alta é min(15 graus por período, limite de yaw); a baixa é metade. Um controle reto por marcha totaliza 21 casos por espécie. Sem alteração de anatomia, relógio, aceleração, limites de velocidade ou reserva. Nenhum candidato inválido é incorporado; Stop/swing são previstos e reexecutados exatamente. O relatório exige todos os casos e registra falhas individualmente; um ponto aprovado não certifica o intervalo contínuo.

Próximas intervenções após os resultados: corrigir a colocação de contatos em curva conforme primeira falha (janela tangencial/rotacional e fase); certificar entrada/saída com aceleração e frenagem; perseguição/interceptação de alvos móveis e bote terrestre. A7.1 não certifica essas ações futuras e não admite o controlador em produção. O objetivo inicial é obter evidência comparável antes de modificar o núcleo.

`cargo fmt --all`, depois `bash tools/run_stage24_h4_a7_curves.sh all`. O runner preserva os logs e replays inclusive em reprovação.

## R2 — fase contínua na curva

R1: 27/63 PASS; todos os controles retos e Creep passaram. Os 36 arcos
Walk/Run falharam no início da curva, ao abandonar a fase por distância.
R2 habilita explicitamente a fase em arcos Walk/Run no executor A7. A fase,
os offsets por distância, as escalas de swing e as janelas AEP/PEP permanecem.
A meta do próximo pé é transformada da trajetória reta à curva pela pose
prevista no meio do stance nominal (soma discreta dos ticks a comando
constante). Nenhuma âncora existente ou swing reservado é alterado. A hipótese
é auditada com os mesmos limites, a mesma velocidade e as mesmas previsões.
Creep e os controles retos não mudam. O verificador exige ao menos dois
pousos por pata no arco e registra a política usada.

`ARANHAPET_H4_A7_CURVE_LEAD=1.0` (padrão) usa a previsão completa;
`0.0` isola a manutenção da fase sem correção de alvo; valores intermediários
são ablações experimentais. Nenhum fallback silencioso é aplicado.
O resultado dinâmico permanece a condição de fechamento da A7.1.
