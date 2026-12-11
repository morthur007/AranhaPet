# H2.1b — Rigs anatômicos: postura neutra experimental

Base H2.1a: `848ef8afa7f7d493ef41ff4f35931666ef4cc3a6`. O relatório
`stage24-h21a-resultados-fedora43.tar.gz` aprovou fmt, morphology (5/5),
Clippy e 346 testes Rust. Os blobs pós-diff de lib, morphology e seus
testes coincidem com o checkpoint remoto.

## Escopo

Construtor separado de `CanonicalSpecies`, `Shadow3D::with_attachments`
e `FreeRuntime`. Estes ainda usam o rig genérico certificado, com
`R_canon` inalterado. Nenhuma nova espécie é admitida em produção.
O resultado é uma geometria 3D neutra, um proxy planar de dois elos por
pata e uma sondagem do construtor planar real, sem executar ticks motores.
O H2.2/H2.4 deverão calibrar e validar a dinâmica antes da admissão.

## Proveniência

As três observações em `species/morphology` permanecem imutáveis.
Os arquivos `species/rigs` declaram exclusivamente hipóteses de engenharia:
dimensões desconhecidas, coxa/trocânter, divisão de patela/tíbia,
simetria bilateral, espessura de cápsula, posição da inserção,
orientação de contato, altura e extensão. Não são medições novas.
A divisão da patela/tíbia da Trochosa conserva seu total publicado.

| Hipótese (mm) | Phidippus | Trochosa | Latrodectus |
|---|---:|---:|---:|
| Altura do prosoma | 2.3 | 2.4 | 1.9 |
| Altura do abdômen | 3.7 | 3.0 | 5.5 |
| Folga ventral do prosoma | 1.4 | 1.8 | 3.0 |
| Coxa adicionada | -- | 0.9 | 0.85 |
| Trocânter adicionado | -- | 0.5 | 0.45 |
| Fração da patela no combinado | -- | 0.35 | -- |

Comprimentos completos dos corpos são convertidos a semieixos. A origem
local é o centro do prosoma. O abdômen tem sobreposição longitudinal
de 0.02 L e é elevado quando necessário para manter a folga ventral.
O comprimento do envelope não é imposto como exatamente L. O COM
aproximado usa volumes de elipsoides com densidades iguais, sem massa
medida nem contribuição das patas. Boca, olhos e fiandeiras são âncoras
geométricas provisórias. Raios das cápsulas são comuns por segmento para
cada espécie; não foram ajustados durante a validação.

A postura neutra usa raízes distribuídas na superfície do prosoma e
contatos radiais em 74% do comprimento de cada cadeia. Cada par mantém
seus sete comprimentos completos e usa o IK reduzido existente com
restrições. A hipótese de dois elos planares iguais usa a mesma soma
de comprimentos; o joelho virtual não é uma articulação anatômica.
A orientação do proxy da pata IV de Latrodectus difere para evitar
cruzamento do proxy na postura neutra; isso não altera a cadeia 3D.

## Gates estáticos

- L = 164 u em todas as espécies; R_max calculado do proxy, distinto de L.
- As reservas 8 u de alcance e 6 u de cápsulas do B6 são preservadas em L=164.
  No teste de escala 2x ambas crescem proporcionalmente com L.
- As faixas angulares são as mesmas faixas de triagem de generic,
  não limites biológicos por espécie ou por par.
- Verifica comprimento rígido e contato, limites articulares,
  folga corpo/patas com o mesmo teste conservador cápsula/elipsoide
  (exceção apenas do primeiro segmento da coxa no prosoma), altura,
  colisões inter-patas, polígono de apoio total e das duas combinações
  tetrápodes neutras, simetria, integridade da morfologia.
- Constrói `Simulation` em tick 0 com a geometria planar candidata e
  template de marcha genérico, valida o `FrameReport` e a reserva planar
  `MarginGuard::validate_continuous`. Não executa o motor.
- Rejeita hipóteses inválidas, redundantes e postura cruzada.
- Gera SVGs na mesma escala, CSV de juntas reais e relatório `rigs.html`.

O contato é a extremidade da linha central do tarso em z=0, como no B6;
não representa a área de contato de uma cápsula com o substrato.
A folga corporal é calculada para a postura neutra, não durante inclinação.
Não há certificação de torque, massa, taxa angular dinâmica, transferência
de apoio, marcha, giro ou salto. O audit estático não demonstra limites de
taxa: as velocidades são zero por construção. Não promover este gate a B6
dinâmico. O R_max do proxy é uma cota geométrica conservadora do alcance
planar, não um limite funcional certificado nem a extensão das cápsulas.

## Execução

`bash tools/run_stage24_h21b_checks.sh`

Estado esperado: `H2_1B_STATIC_PENDING_REVIEW`. Se a triagem falhar,
manter a evidência, corrigir somente hipóteses ou geometria com justificativa,
sem diminuir reservas nem alterar os dados publicados.
