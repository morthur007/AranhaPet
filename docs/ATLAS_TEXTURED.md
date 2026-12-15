# AranhaPet — assets e renderização anatômica

Base consultada: `stage24-skills`, `96394e0911edd2afb4de48534738a441039b5cf4`. A mudança é aditiva e não altera o motor, os rigs, o cérebro, a ecologia, o Cargo.toml nem o Cargo.lock. O `spider-render` já possui resvg/tiny-skia, ron e serde. O exemplo usa o dev-dependency já existente do bridge.

## Aplicação

Extraia o pacote fora do repositório. Na raiz da branch stage24-skills:

```sh
bash /caminho/aranhapet_atlas_patch/apply.sh .
# Fedora: dependências apenas para ferramentas de desenvolvimento
sudo dnf install python3-numpy python3-pillow python3-opencv
bash tools/run_textured_checks.sh out/textured 120 12
```

O runner usa o SharedLife real com 1 exemplar de cada um dos cinco morfotipos; produz PNG RGBA recortado por indivíduo e por frame, um TSV com posição/dimensões e um index.html para reproduzir as imagens. 12 é pixels/mm; use 4, por exemplo, para visualizar aranhas pequenas. A simulação continua a 240 Hz e a saída é amostrada a 60 Hz. Não há renderização no Shell nesta etapa.

## Compilador

```sh
python3 tools/spider_assets/compile.py
python3 -m unittest discover -s tools/spider_assets -v
python3 tools/spider_assets/preview_fixture.py out/asset-fixture
```

O compilador lê os JPEG/WebP originais; separa 60 componentes principais por atlas; classifica por coluna, linha e segmento; recorta com recuperação de cerdas próximas, descontamina as bordas e empacota sem redimensionamento. A ordem do atlas auxiliar de palpos foi inferida como lobo, papa-mosca, pavão fêmea, pavão macho, caranguejo (esquerda para direita). O atlas de macho Maratus já tinha palpos curtos, por isso o sprite chamado extended nesse caso é apenas a pose original, não uma extensão comprovada. O arquivo `sprites.json` contém regiões originais, regiões empacotadas, pivôs e hash do original; `sprites.ron` é o contrato de runtime. Pivôs são estimados e revisáveis, não medidas anatômicas. Uma nova organização de atlas que quebre a convenção deve falhar explicitamente, não trocar patas silenciosamente. Não há editor de calibração interativo ainda.

A cor amarela de Misumena é um alvo cromático heurístico, gerado com a mesma geometria e canal alfa. O cache Rust interpola 65 níveis (0..64) da pigmentação fisiológica existente em `BioState`. Não cria uma anatomia masculina inexistente no catálogo atual.

## Renderizador

`spider_render::textured` usa `Frame3D` e os elipsoides do rig. `RenderFrame` fornece `Pixmap` RGBA premultiplicado e origem em pixels. A orientação é +X local para frente, +Y para a direita e Z positivo para fora do plano. O atlas original tem corpo com frente para cima; patas têm extremidade proximal à esquerda. Mapeamos por nome L1..L4/R1..R4, não pelo índice alternado da imagem. Os dois pivôs de cada sprite são mapeados aos dois pontos do IK por transformação afim; a espessura é independente. A largura visual padrão é 1,8× o diâmetro da cápsula de colisão; na caranguejo, pares I e II têm mais 1,3×. São ajustes gráficos revisáveis, sem efeito físico. O `reference_width` é a mediana por segmento, preservando diferenças entre pares e os tufos do Maratus macho. A projeção dorsal é padrão, com opção de shear em Z. O corpo usa rotação, pitch e roll; os palpos usam dois estados e rotação independente. Não há interpolação de malha entre as poses nesta etapa. Profundidade usa ordenação aproximada por Z; a transparência externa é preservada. IK inválido é contado e omitido. Limite de superfície 8192 px por eixo. O código Rust ainda precisa de compilação/Clippy no Fedora; neste ambiente não havia toolchain Rust nem acesso direto para git clone.

## Validação realizada

- Cinco atlas com 60 componentes cada, mais 10 palpos novos; cinco pacotes de 62 sprites.
- 310 IDs validados, sem sobreposição de retângulos empacotados; pivôs dentro das regiões e transparência fora delas.
- Misumena amarela: canal alfa idêntico ao branco, pixel a pixel.
- A prévia `preview_fixture.py` utiliza dimensões dos perfis I6, mas **poses sintéticas**. Não comprova a animação do motor Rust. A validação real é `tools/run_textured_checks.sh`.
- A viúva-negra não tem atlas enviado; fica fora deste exemplo texturizado. Sua simulação anterior continua intocada. Macho Misumena também não disponível.
- Não foi feito push ao GitHub. O pacote deve ser aplicado localmente.
