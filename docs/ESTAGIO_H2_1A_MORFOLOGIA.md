# H2.1a — Base morfométrica e contrato de dados

Base: H1 aprovado, checkpoint `15c9617ebf196850311113e976ae74467c4db40c`.
Este incremento é somente de dados e API de pesquisa: não admite uma nova
espécie no motor, não muda a anatomia generic nem o R_canon legado.

## Separação de grandezas

- `body_reference` L: referência anatômica em mm.
- `BodyUnits`: L explicitamente escolhido em unidades de simulação (u).
- `R_max`: alcance do rig, a calcular pela geometria, não igual a L.
- `R_canon`: constante histórica do loader generic, preservada.
- `Scale`: conversão para pixels físicos, independente de L e do relógio.

A ordem I–IV representa pares bilaterais, I anterior. A simetria esquerda/direita
será uma hipótese do rig. A anatomia possui sete segmentos, da coxa ao tarso.
Comprimentos, larguras e alturas no cadastro são dimensões completas, não
semieixos. Nenhuma medida ausente é preenchida automaticamente. `Measured`
registra valores publicados, `Derived` uma transformação aritmética, `Hypothesis`
uma escolha explícita de modelagem e `Missing` uma lacuna. Os totais publicados
mantêm sua cobertura original. Hipóteses de comprimento proximal e divisão
patela/tíbia são fornecidas ao método `complete`, sem alterar as observações.

## Referências escolhidas

1. Salticidae: Phidippus regius, fêmea da microtomografia de Nabawy et al.,
   Scientific Reports 8:7142 (2018), DOI 10.1038/s41598-018-25227-9,
   seção Spider morphology e tabela 1.
   https://doi.org/10.1038/s41598-018-25227-9
   L provisório = 4.1 + 7.6 = 11.7 mm, uma soma derivada das partes
   do espécime escaneado, não o comprimento medido do exemplar de salto
   de 15 mm. Comprimentos de segmentos = total por pata vezes percentual
   publicado; a precisão aparente do produto não aumenta a precisão original.
   Os modelos CT suplementares são candidatos para medir inserções e volumes.

2. Lycosidae: Trochosa ruricola, fêmea de Wakamiya, Aomori, 24/09/1977.
   Tanaka, Lycosid Spiders of Japan II. The Genus Trochosa C. L. Koch,
   Acta Arachnologica 36(2), 93–113, descrição da fêmea na p. 99.
   https://www.jstage.jst.go.jp/article/asjaa1936/36/2/36_2_93/_pdf
   L = 11.6 mm. Os totais das patas omitem coxa e trocânter e a publicação
   agrupa patela e tíbia; não repartir esse grupo como se fosse medição.

3. Theridiidae: Latrodectus occidentalis, holótipo fêmea CNAN-T01589.
   Valdez-Mondragon & Cabrera-Espinosa, European Journal of Taxonomy 897
   (2023), pp. 35–36. Descrição taxonômica acessível em
   https://zenodo.org/records/8415063
   L = 10.7 mm. A escolha deste exemplar substitui L. hesperus como
   referência morfométrica inicial porque há medidas de cinco segmentos
   para todos os pares. Dados funcionais de L. hesperus não podem ser
   tratados como medidas da mesma espécie. Coxa, trocânter e dimensões do
   abdômen permanecem desconhecidos neste cadastro.

## Próximo incremento: H2.1b

- Completar dados via fontes, ou declarar hipóteses auditáveis.
- Definir volumes do prosoma/abdômen, raios de cápsula, altura e inserções;
  escolher posições de repouso e limites articulares por par.
- Produzir o rig planar e 3D a partir de um perfil, mantendo loader generic
  intocado. Separar limites anatômicos de limites funcionais certificados.
- Executar B1–B6 sobre as poses e trajetórias candidatas; não ampliar a
  tolerância de colisão para obter aprovação. Registrar folgas, alcance,
  suporte, postura, ângulos e estabilidade. Um perfil incompleto não poderá
  ser encaminhado automaticamente ao FreeRuntime.

H2.2 normalizará parâmetros de movimento em BL/s, BL/s², BL e rad/s.
H2.3 separará o catálogo de habilidades e seus estados de certificação do
temperamento. H2.4 comparará visualização, postura, marcha básica e giro.

## Gates deste incremento

`cargo test --locked -p spider-bridge --test morphology -- --nocapture`
carrega os três perfis, verifica os totais e a distinção de cobertura,
normaliza medidas e rejeita hipóteses redundantes/dados inválidos.
A suíte integral e Clippy continuam obrigatórios. Nenhum teste deste
incremento demonstra admissibilidade geométrica B6.
