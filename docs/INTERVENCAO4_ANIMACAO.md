# Intervenção 4 — animação visual exagerada

Base conferida: `morthur007/AranhaPet`, branch `stage24-skills`, commit
`e95b984a0ed6dc67197631f3a7a123ee5f8a5850`. Nenhuma alteração em
spider-core, world, brain, ecologia, rig anatômico, Cargo.toml ou Cargo.lock.

## Contrato

- Uma instância de `AnimationState` por indivíduo. O tempo vem do relógio real
  da simulação; as fases vêm de `HuntPhase`, `social::Mode` e `BioState`.
- Todas as sete peças de uma pata compartilham a mesma cadeia visual. A última
  articulação coincide exatamente com a saída do IK. A sobreposição da coxa é
  apenas uma extensão do desenho para dentro do prossoma, não da cadeia.
- Coxas ficam abaixo do corpo; outros segmentos são ordenados por profundidade.
  O abdômen gira em torno do pedicelo; a largura do leque cresce com o display.
- Pitch, roll, compressão, impulso e palpação dependem da fase. Os ganhos são
  maiores em escalas pequenas e variam por táxon. O estado morto não pulsa.
- Os dois palpos têm transições independentes de 17 níveis, com interpolação
  RGBA pré-multiplicada. A pigmentação da caranguejo inclui essas transições.
- O leque real é recortado do WebP anexado, mantido como sprite auxiliar
  `display.png`/`display.ron`/`display.json`; o atlas base conserva 62 peças.
  O macho usa 17 texturas intermediárias de dimensões normalizadas e uma
  transformação geométrica contínua. O display é dirigido por `BioState.display`
  e `signal`, não é forçado no cenário normal. O terceiro par usa a dança real
  do rig; não se move um pé apoiado para inventar outro aceno.
- `render_textured` continua disponível com o contrato original. Para animação,
  use `render_animated` com a amostra de `AnimationState`. Sem nova dependência.

## Aplicar

Na raiz do repositório, execute `bash /caminho/AranhaPet_intervencao4/apply.sh .`.
O instalador lê os arquivos locais, valida os blobs de referência (aceita também
Rustfmt e a correção anterior de Clippy), formata apenas os arquivos Rust novos/
modificados, gera `aranhapet-interv4.patch` pelo Git, verifica com `git apply
--check`, e aplica. Não cria commit. `--check` gera o patch sem aplicar.
Se houver uma tentativa parcialmente aplicada, o instalador recusa a base
inesperada; preserve suas alterações antes de restaurar os arquivos de referência.

## Validar no Fedora

```sh
bash tools/run_animation_checks.sh out/animation4 600 4
xdg-open out/animation4/index.html
```

O runner verifica Python, Rustfmt, Clippy, testes Rust, build e cinco fixtures
reais: normal, corte, salto, lobo e emboscada. Cada replay tem `summary.json`.
Uma janela curta pode não conter todos os comportamentos; consulte a telemetria.
Para uma inspeção isolada, sem repetir toda a suíte:

```sh
cargo run --locked --release -p spider-bridge --example textured_shared -- out/courtship 1200 4 courtship
python3 tools/spider_assets/build_animation_replay.py out/courtship
xdg-open out/courtship/index.html
```

O replay utiliza o PNG nativo e a origem física. A câmera individual tem
extensão constante em todo o replay, preservando o movimento relativo ao corpo.
Há zoom, passo quadro a quadro e reprodução lenta. Os frames são pré-carregados.

O compilador base passa a exportar também o leque:
`python3 tools/spider_assets/compile.py`. O WebP fonte acompanha este pacote.

## Limites

Não foi possível compilar Rust no ambiente de preparação. Foram validados o
recorte real, a reprodutibilidade do PNG, os testes Python e o mecanismo de patch
com uma fixture dos arquivos anteriores. A qualidade visual e a compilação
nativa precisam ser confirmadas no Fedora. Os ganhos são parâmetros iniciais;
exagero não implica anatomia perfeita. A abertura utiliza uma mistura de duas
imagens normalizadas, não um modelo 3D com abas articuladas. Higienização não é
simulada por um estado próprio no motor; o patch não inventa esse comportamento.
