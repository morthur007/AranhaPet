# H1.4 — política comportamental no mundo contínuo

Base: stage24-skills, H1.3 aprovado sobre 47be5904d75f75b8b8d88fe5dc10e9b304dc99ac.
O pacote Fedora de H1.3 registrou os cinco gates PASS, 324 testes Rust e
216000 ticks ecológicos pareados (seeds 7, 17 e 29), com 565 pousos por
conjunto de trajetórias sem contar a repetição. Aplique H1.4 depois de H1.3.

## Contrato

- `Brain` e `SpatialBrain` especializam a mesma `BrainPolicy<C>`; não há
  uma segunda política de utilidade, nem mudanças nos temperamentos.
- `SpatialCandidate` tem ponto XY, região, custo e erro angular próprios.
  `Goal::GoToPoint` chega ao `FreeRuntime`; o host legado rejeita esse tipo.
  Comparação de destino espacial é euclidiana. A memória usa células 5×5
  estáveis no domínio seguro. Os pontos de descanso/exploração não são
  esconderijos físicos e não limitam movimento. Os trilhos legados continuam
  nos seus ensaios, sem reinterpretar `rail`/`s` como coordenadas.
- Candidatos de fuga locais em oito direções e dois raios; o alvo de fuga
  comprometido permanece consultável. Candidatos de caça usam o alcance da
  boca real, amostrando 16 orientações e a direção radial direta. Somente
  estímulos percebidos recebem candidatos; presas aéreas não têm candidato
  de aproximação terrestre. Candidatos fora da zona segura são descartados.
  O custo XY é uma estimativa de planejamento, não prova de capacidade motora.
- `ContinuousSession`: observação da pose pré-motor, avanço Eco, conversão
  física/canônica, percepção e decisão, execução do tick protegido, captura
  por `Eco::capture` com boca pré-motor e ACK exclusivamente no próximo tick.
  Falha parcial encerra a sessão. Hold biomecânico continua latched até
  recuperação explícita; não há reset de marcha nem remoção de presa por Brain.
- Eventos de janelas são ignorados. Estímulos externos não podem usar IDs
  reservados, espécies de presas ou `Kind::World`. A tela é a única fronteira.
- A política conserva sua cadência, drives, FOV, reflexos, histerese, memória,
  critérios de tamanho/contato e alimentação. O motor B6 não foi modificado.

## Gate amostrado

`cargo fmt --all`, então `bash tools/run_stage24_h14_checks.sh`.

1. Política espacial: objetivo XY, comparação por distância, visita de região,
   serialização/replay; regressões legadas conservadas.
2. Captura controlada de mosca pousada a 45 u da boca, com aproximação
   real, prova física, remoção única, ACK no tick seguinte e redução de fome.
3. Mosca aérea e estímulo externo forjado não geram captura; relógios protegidos.
4. Exploração pareada com/sem mudanças de janela, igualdade de frame, decisão,
   ecologia e hash; chegada e memória regional comprovadas.
5. Piloto de nascimentos automáticos de 600 ticks, relógios e ACK consistentes.
   Usa taxa diagnóstica de 1/s; não altera arquivo de configuração. Captura
   espontânea não é requisito desse piloto. Nenhuma violação biomecânica.
6. Reflexo por vibração atrás do corpo: fuga XY; cursor fora do FOV não
   gera percepção nem reflexo.
7. Rustfmt, Clippy integral e suíte workspace.

Não certifica soaks longos, taxa de captura espontânea, corrida extensa, todos
os reflexos em ecologia natural, salto, UI final nem eficiência integrada.
Esses resultados serão avaliados em H1.5 e nas etapas posteriores pertinentes.
As escolhas de grade, amostragem e fuga são iniciais, não parâmetros biológicos.
