# AranhaPet — etapas gráficas 5 e 6

Base: `stage24-skills`, `b651ddab7c516956838fb11bf85fd388bf6b88d3`.

## Contrato de arquitetura

- `SharedLife` continua sendo o único mundo autoritativo. Não há um segundo cérebro ou scheduler em JavaScript.
- `aranhapet-desktop` é um binário Rust independente, usando `render_animated` e um `AnimationState` por indivíduo. Mantém os cinco morfotipos, a corte, o pigmento, a caça, os custos e a mortalidade existentes.
- 240 ticks físicos/s como objetivo; renderização a 60 FPS (ou 30), sem aumentar o delta do motor. Se CPU estiver saturada, a simulação pode atrasar em vez de dar saltos de tempo ilimitados.
- A extensão GNOME 48/49 cria atores não reativos e sem struts, somente sobre a área útil do monitor principal. Não captura cliques, não lê o cursor, nem executa operações de janela. Fica oculta na visão geral e em tela cheia; quando a extensão é desativada, o processo salva e termina.
- Apenas os retângulos RGBA8 premultiplicados das entidades são enviados; não há framebuffer de tela inteira, PNG temporário, servidor TCP, rede, biblioteca nova nem processamento de atlas no Shell.
- A fila de transporte mantém no máximo um frame pendente (além do frame em escrita). O consumidor lento não acumula uma fila de frames históricos.
- A instalação é local, sem sudo. As texturas da etapa 4 são reutilizadas. Os insetos usam sprites procedurais simples; água e substratos usam marcadores opcionais. O obstáculo sintético ainda é invisível; a integração com janelas reais é etapa 7.
- O habitat inicial possui uma aranha-lobo, uma papa-mosca, um pavão macho, um pavão fêmea e uma caranguejo fêmea. Não há atlas de viúva-negra ou caranguejo macho nesta versão.

## Escala, dimensões e checkpoints

10 px/mm é a escala solicitada. Os pixels são unidades lógicas do GNOME; em escala de desktop 100% coincidem com os pixels físicos. A conversão é uniforme, tanto para posição quanto para o sprite. Em 1920×1040 de área útil o habitat novo mede 189×101 mm, deixando uma margem de apresentação. Dimensões do habitat são limitadas a 160–1000 × 96–1000 mm. Para uma tela menor ou um checkpoint de habitat grande, reduz-se a escala efetiva uniformemente, nunca apenas o tamanho do sprite ou apenas a distância física. O runtime registra a escala efetiva no stderr.

`Config.desktop_mm: Option<[u16; 2]>` é opcional. `None` mantém os tamanhos, o comportamento do gerador de terreno e o formato Debug usado nos hashes dos checkpoints de laboratório. `Some` ajusta somente a área e posições de marcos fixos; não escala anatomia, velocidades, raios de detecção, alcance ou custos. Cenários de teste especializados continuam usando `None`. O tamanho do habitat fica no próprio checkpoint. Trocas de resolução preservam o mundo salvo e podem reduzir a escala, sem teleportar animais ou invalidar contatos.

O estado real fica em `${XDG_STATE_HOME:-$HOME/.local/state}/aranhapet/world.ron`. Checkpoint a cada 10 segundos, início e parada normal. O próprio `SharedLife::save` valida o mundo antes de gravar. Um lock de arquivo impede duas instâncias de escrever o mesmo mundo. Se o processo for morto à força, pode perder o intervalo desde o último checkpoint. O tempo não avança enquanto o runtime está desligado; não há morte retroativa durante logout/suspensão. Não há respawn de aranhas mortas; carcaças consumidas deixam de ser apresentadas.

## Instalação

Na raiz do repositório, depois de aplicar o pacote:

```sh
cargo fmt --all
bash tools/run_desktop_checks.sh
bash tools/install_gnome.sh
gnome-extensions enable aranhapet@morthur007
```

Em Wayland, caso a extensão ainda não apareça no Shell ou uma versão anterior esteja carregada, saia da sessão e entre novamente. Não desative a validação de versões. Para Fedora 43, o alvo principal é GNOME 49. O script também admite GNOME 48 pela API de St.ImageContent correspondente; não anuncia suporte a 50/51.

Preferências:

```sh
gnome-extensions prefs aranhapet@morthur007
gnome-extensions disable aranhapet@morthur007
```

Desabilitar salva e para o processo; reabilitar retoma o mundo. Para diagnosticar:

```sh
gnome-extensions info aranhapet@morthur007
journalctl --user -b | grep -Ei 'AranhaPet|aranhapet-desktop|aranhapet@morthur007'
```

Para começar um **novo** habitat, primeiro desabilite a extensão, confirme que não existe processo `aranhapet-desktop` e mova (não apague) o checkpoint para outro nome:

```sh
state=${XDG_STATE_HOME:-$HOME/.local/state}/aranhapet
mv "$state/world.ron" "$state/world.backup.ron"
gnome-extensions enable aranhapet@morthur007
```

## Runtime sem GNOME

```sh
cargo run --locked --release -p spider-bridge --bin aranhapet-desktop -- \
  --root "$PWD" --state out/standalone/world.ron --width 1920 --height 1040 \
  --scale 10 --fps 60 --headless --frames 600
```

Sem `--frames`, o runtime é contínuo. `--headless` não carrega sprites. Para integração com um cliente, retire `--headless` e use `--control-stdin`: o cliente lê stdout e fecha stdin (ou envia `stop\n`) para pedir salvamento e término. Não escreva a saída APF1 no terminal. O encerramento abrupto por Ctrl+C não é uma parada graciosa; o checkpoint periódico permanece disponível. `--unpaced` é exclusivo de ensaios finitos.

## APF1 — contrato portátil

Todos os inteiros são little endian. Um pipe de bytes transporta pacotes completos; leituras parciais são normais. O cliente lê exatamente 4 bytes (`u32`, comprimento do payload, máximo 16 MiB), depois o payload inteiro. Não interpretar leituras de pipe como limites de frames.

Cabeçalho do payload, 24 bytes:

| Offset | Tipo | Campo |
|---:|---|---|
| 0 | `[u8;4]` | `APF1` |
| 4 | `u64` | tick da simulação |
| 12 | `u32` | largura do habitat projetado |
| 16 | `u32` | altura do habitat projetado |
| 20 | `u32` | número de registros, máximo 64 |

Cada registro (32 bytes + pixels):

| Offset | Tipo | Campo |
|---:|---|---|
| 0 | `u32` | tipo: 1 aranha, 2 inseto, 3 água, 4 substrato |
| 4 | `u64` | ID estável dentro do tipo |
| 12 | `i32` | origem X em relação ao centro da área útil |
| 16 | `i32` | origem Y em relação ao centro da área útil |
| 20 | `u32` | largura, 1–2048 |
| 24 | `u32` | altura, 1–2048 |
| 28 | `u32` | flags: bit 0 = aranha morta |
| 32 | bytes | `w*h*4` RGBA8 premultiplicado, row-major, stride `w*4` |

O frame é um snapshot completo de apresentação: IDs ausentes são removidos. Ticks podem saltar quando a fila descarta um frame. O cliente rejeita versão, dimensões, flags, tamanho ou IDs duplicados inválidos. No GNOME, os pixels são enviados diretamente a St.ImageContent com Cogl.PixelFormat.RGBA_8888_PRE. Um backend Win32 futuro pode usar os mesmos bytes (convertendo para BGRA premultiplicado quando necessário), sem refazer os atlas.

## Validação

`tools/run_desktop_checks.sh` usa diretório de teste separado e executa:

1. Testes dos assets e Clippy sem supressões.
2. Testes Rust de renderização, habitat customizado, preservação de rigs, checkpoint e determinismo.
3. Teste Rust do formato binário e fila de frames.
4. 60 frames reais a 10 px/mm + retomada por 12 frames; verificação dos ticks, dimensões, contagem e alfa premultiplicado em Python. Se Node estiver disponível, os mesmos bytes são decodificados pelo protocolo da extensão.
5. Verificação do esquema GSettings quando a ferramenta está instalada.

O teste dentro do GNOME é manual: confirmar que as aranhas aparecem acima das janelas, que cliques atravessam o overlay, que a visão geral/tela cheia não ficam obstruídas, e que desativar/reativar preserva o mundo. Se houver excesso de CPU, testar 30 FPS sem alterar a frequência física-alvo. A extensão ainda não foi executada num compositor GNOME real no ambiente de entrega.
