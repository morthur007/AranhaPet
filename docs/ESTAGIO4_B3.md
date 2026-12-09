# Estágio 4 · B2.1 e B3 (candidatos)

Base: `c1e606445df22610b73ca77a2c7401b4399482f2` (B2). A rodada Fedora teve 33/39 contratos verdes, 45.900 ticks completos, seis falhas repetíveis, todas em `moving_fly` e `explore_T`. As regressões da Etapa A passaram. Nenhuma alteração do motor, marcha, IK, limites ou snapshots.

## B2.1: execução das ações

* Strike no moving_fly: tick 936 inicia desaceleração a partir de 15 u/s, tick 948 retorna a Stalk antes de completar o assentamento. Repetição até tick 1799, sem captura. Histerese usa o raio de Strike para entrar e o raio de Stalk para sair, mantendo o compromisso através da troca de pace. Perda de percepção, presa decolando, tamanho excessivo ou reflexo ainda abortam imediatamente. Não muda a política de frenagem nem a emissão certificada do runtime.
* Explore no T: primeiro destino da direita era s=0, vértice compartilhado (1200,800). A chegada ocorreu em (1200,794,03), dentro da tolerância de 6 u; a contagem de visitas subiu sem transferência. Pontos compartilhados são apenas trânsito/escape, não refúgio. Candidatos interiores são extraídos dos segmentos visíveis. O ponto de descanso/exploração precisa estar a mais de attach_dist + goal_tolerance de outros trilhos caminháveis. Gate mantém transferência obrigatória e exige entrada física no trecho exclusivo à direita (x>1231 ou y>1031 no T).
* Os 39 contratos B2 e os novos testes de regressão continuam mandatórios. Não declarar a B2.1 aprovada até executar o runner em Fedora.

* Preparação para formigas: presa terrestre mais rápida que Creep exige Run; uma perseguição já iniciada a formiga não alterna Run/Creep a cada mudança de velocidade da presa. A espreita continua para moscas.

## B3: ecossistema (pilot)

Ver `docs/ECO_CONTRACT.md`. Não promove novos limites motores. Formigas e moscas físicas vivem em pixels de tela; a fronteira transforma os estímulos e a distância de captura a cada tick. O BrainHost continua sendo o único controlador da aranha. O piloto não é o soak de 1 h/24 h nem uma calibração etológica.
