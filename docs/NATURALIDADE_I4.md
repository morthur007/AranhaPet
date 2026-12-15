# I4 — Ferramentas cognitivas e população

Base `6a44e5abb16801a6bc26ff6d05ececa54691ae49`. Mantém marcha I1.1, seda congelada, captura I3 e mecanismos de contato I3.1. Apenas Phidippus e Trochosa no mundo padrão. Não adiciona skins, espécies, reprodução, camuflagem nem integração com janelas do SO.

- IDs de aranhas são slots persistentes, não reutilizados. 1–8 indivíduos; a arena pode rejeitar uma população sem área de nascimento livre. `--phidippus N --trochosa N`; padrão 1+1. Os quatro encontros controlados exigem 1+1.
- Percepção social cacheada por ID: visual 30 Hz, vibracional 60 Hz, decisões 20 Hz com reflexo próximo a 240 Hz. Física permanece 240 Hz, sensoriamento de insetos anterior preservado. Uma ação social focada por indivíduo; todos os vizinhos continuam na barreira geométrica. A troca de alvo não transfere a captura nem contato pendente.
- Memória esparsa de 12 mm (máximo 320 células), sem mapa de recursos verdadeiros: visitas, risco por eventos percebidos/dano, alimentação por consumo real, água efetivamente bebida e segurança por permanência. Meias-vidas de risco e alimento: 45 e 100 s. Pontua destinos e ponto intermediário, não é planejador completo de caminhos ponderados. Abrigo significa ponto de repouso conhecido/seguro, ainda não toca ou esconderijo real.
- Priors de sucesso Beta(2,2), registros de evasão/defesa/ataque e caça efetiva. Evasão/defesa: separação e saúde, ataque: predação real, caça: consumo após Event::Attacked. Uma tentativa de caça abortada não é sucesso. Registros por oponente não implicam reconhecimento biológico perfeito; IDs são uma aproximação de engenharia. Risco e aprendizado influenciam escolhas, duração de evasão/defesa e viés limitado de distância de ataque (até 0,12 BL). Não altera ganho de alimento nem dano para obter aprovação.
- Traços individuais de seed, independente do RNG ecológico. Valores provisórios [0,25;0,75]. Fixtures usam perfil neutro. Rotinas de baixa prioridade: inspeção girando, gesto de limpeza de uma pata anterior por vez (sete apoios e IK), busca de local seguro para repouso quando moderadamente fatigada. Não é animação completa de limpeza oral/pedipalpos; pode ser interrompida por necessidade ou ameaça. Nenhum bônus fisiológico fictício.
- Checkpoint versão 3 (reconstrução determinística). Fingerprint inclui memória, pares, traços e estado compartilhado. Snapshot direto e execução em tempo real são I5. Não aceita checkpoints v2 com política diferente.
- Exporta `memory.tsv`, `peer_memory.tsv`, `learning.tsv`, `survival.tsv` por ID e replay 60 FPS. O relatório gera mapas finais de memória e mede bloqueios por par. Teste de população 4, singleton, gesto geométrico, memória local, aprendizado real, regressões e retomada. Sucesso em testes não certifica realismo biológico.

## Executar

```bash
cargo fmt --all
bash tools/run_i4_checks.sh
```

O runner preserva falhas no ZIP. `out/naturalidade-i4/group.html` é o habitat de quatro aranhas, `single.html` mostra rotinas sem presas; `group/memory.html` é memória final. Para uso manual: `cargo run --release --locked -p spider-bridge --example procedural_world -- out/grupo 120 --phidippus 2 --trochosa 2 --seed 45 --replay`.
