# I5 — Vida contínua e snapshots diretos

Base: I4 aprovada (25 gates / 43 testes). Nenhuma mudança nas regras de locomoção,
caça, cognição, mortalidade ou espécies.

## Persistência

- Formato RON v4, envelope com configuração, assinatura de rig/arena, checksum e
  payload do estado mutável. Estado de motor, pé/swing, salto, percepção, cérebro,
  necessidades, reservas de presas, água, RNG, memória e rotina incluídos.
- A abertura v4 reconstrói uma única vez a geometria estática a partir da configuração
  e dos rigs instalados; não reexecuta os ticks antigos.
- A abertura v3 reexecuta apenas para migração e verifica o fingerprint legado.
  Salvar novamente gera v4. Checkpoints v1/v2 não são suportados.
- Checksum FNV-1a detecta corrupção acidental; não autentica arquivos de terceiros.
  Carregue somente checkpoints locais confiáveis.
- Escrita em arquivo temporário no mesmo diretório, fsync, rename e fsync do
  diretório no Unix. Limite 16 MiB por snapshot. Limite físico de 10 anos
  simulados (a sessão offline continua limitada a 3600 s por chamada).
- Snapshot é versionado para este código e rigs. Não promete migração de futuras
  políticas ou revisões arbitrárias.

## Ao vivo

```
cargo build --locked --release -p spider-bridge --example procedural_world
python3 tools/live_world.py --open
```

Servidor apenas em loopback; navegador é diagnóstico, não overlay desktop.
Sem dependências Python externas. O Rust é a única autoridade física.
Pausa, avanço de 4 ticks, velocidade, introdução de inseto no ponto clicado,
salvamento e restauração explícitos. Autosave a cada 30 s reais; Ctrl+C encerra
e salva. Fechar a aba não pausa. Não há simulação retroativa durante o período
com o processo encerrado. Configuração da população é feita ao iniciar novo habitat.

```
python3 tools/live_world.py --output out/meu-grupo --seed 913 --phidippus 2 --trochosa 2 --open
```

Reabrir o mesmo diretório sem opções de configuração retoma world.ron.
Não há reposição automática de aranhas mortas. Insetos introduzidos pelo usuário
respeitam limites, geometria e conservação, inclusive em mundos sem nascimento
espontâneo. Não são atribuídos a uma aranha. A taxa física continua 240 Hz e
a velocidade solicitada não é garantida se faltar capacidade de processamento.

## Validação

`bash tools/run_i5_checks.sh` executa regressões, sete testes de snapshot (inclui checkpoint I4 real),
comparação de fingerprint após 135 s, e teste HTTP/protocolo do motor real.
Opcionalmente `I4_CHECKPOINT=/caminho/world.ron bash tools/run_i5_checks.sh out/i5-migracao`.
O teste de servidor exige localhost disponível. Use um diretório novo para repetir
a bateria, evitando sobreposição dos artefatos do smoke test.
