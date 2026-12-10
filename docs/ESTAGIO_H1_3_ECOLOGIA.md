# H1.3 — Ecologia contínua

Status: implementação candidata; aguarda validação local.

H1.2: 316 testes Rust aprovados, 8/8 rumos, erro final 3,275001 u,
zero intervenções no ensaio dos oito rumos (relatório 97c74fa, com
formatação local). A nova etapa não altera a mecânica nem o cérebro legado.

## Contrato

- `Habitat::new` conserva a semântica de spans, inclusive quando vazios.
- `Habitat::continuous` representa todo o retângulo físico da tela.
- Formigas nascem em pontos aleatórios, caminham em rumo 2D, fogem
  radialmente da boca e refletem nas bordas; sem aceleração ecológica nova.
- Moscas voam a um alvo 2D, pousam quando alcançam esse ponto e decolam
  por tempo de permanência ou aproximação física rápida da aranha.
- O modelo aéreo ainda é projetado em XY com estado voando/pousado,
  como o legado; não é uma simulação aerodinâmica 3D.
- Os parâmetros físicos, relógio de 60 Hz, RNG, IDs, créditos de spawn,
  caps populacionais e autoridade única `Eco::capture` são reaproveitados.
- A troca de topologia com presas vivas é rejeitada antes de avançar o tick.
- `habitat_from_continuous` converte a tela inteira via Scale;
  `spider_from_free` usa a posição da boca anatômica e velocidade física.
- Nenhuma janela entra na API contínua. Limites das presas são limites
  de pontos, não da extensão gráfica de seus corpos, como no legado.
- O H1.4 conectará percepção, política cerebral e ACK de consumo. Não
  duplicar o cérebro nem declarar caça autônoma certificada nesta etapa.

## Gate amostral

`bash tools/run_stage24_h13_checks.sh` executa fmt, testes específicos,
clippy e regressão completa. A matriz autônoma pareada usa três sementes,
36.000 ticks por trajetória (10 min), dois ecos por semente, com igualdade
exata de estados/eventos, caps, posições e limites de deslocamento. O
ensaio aumenta apenas os créditos de nascimento para encher a população.
Também cobre fuga 2D, reflexão múltipla, pouso/decolagem, captura rejeitada
no ar ou fora dos limites e conversão de escala. O gate H1 completo
permanece no H1.5.
