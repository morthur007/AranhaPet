# H3.2b-R1 — amplitude até wide-240

O H3.2b executou 135 ensaios: 108 PASS e 27 FAIL. A suíte de testes
passou (363 testes); o Clippy apontou três `needless_update`.

- Remover as três atualizações redundantes, sem supressões do Clippy.
- Preservar os controles H3.2a. Nos ensaios H3.2b, os giros começam
  explicitamente com o perfil H3.2a da espécie; registrar essa configuração
  em `turn-stride-trial.txt`. Não é fallback, nem certificação de transição.
- Aumentar o teto de duração em wide-100/120 para 0,28/0,30 s.
- Explorar antecipação de 1,4 a 2,4 s, em incrementos de 0,2 s, com teto
  de swing de 0,38 s. Os alvos podem ser rejeitados; antecipação não é
  comprimento de passada. Variantes early antecipam o disparo em 3 u.
- Usar um limite vetorial de velocidade: para corda de comprimento d e
  deslocamento perpendicular c, `hypot(1.5*d, 3.1*c)/duration`.
  O pico de cada componente é limitado por esses fatores; a norma é
  conservadora mesmo quando os picos não coincidem. Trajetória reta intacta.
- Manter reserva de alcance, colisões 3D, COM, velocidade do pé, comprimento
  máximo do passo e previsões de Stop/swing. Sem alteração de anatomia ou
  velocidade solicitada. Cruzamento planar permanece apenas diagnóstico.

18 variantes × 5 cenários × 3 espécies = 270 ensaios.
O runner H3.2b e os replays existentes são reutilizados. O gate dinâmico
continua exigindo uma variante qualificada por espécie. Nenhuma variante é
certificada sem execução no Fedora; falhas e replays são preservados.
