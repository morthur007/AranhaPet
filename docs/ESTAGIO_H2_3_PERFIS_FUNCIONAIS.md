# H2.3 — Perfis funcionais declarativos

Base: `7fceca8f6f8b81bdcc7b47326ca7b9484d91fcd1`, H2.2 aprovado no Fedora 43:
357 testes Rust, quatro gates PASS; os cinco blobs modificados coincidem com
os hashes do relatório H2.2. H1 e os rigs estáticos H2.1 continuam como regressão.

## Contrato

`species/functional/<espécie>.ron` declara 26 capacidades do escopo do projeto.
`Primary`, `Complementary`, `Limited` são prioridades funcionais; `Deferred`
é uma capacidade fora da implementação imediata; `Disabled` é excluída do
escopo inicial, não uma alegação de impossibilidade biológica. A admissão é
separada: toda habilidade em escopo retorna `AwaitingCertification`; as demais
`Deferred`/`Disabled`. Não existe um estado Ready configurável. O registro não
substitui o gerenciador H9 nem altera o cérebro, o motor ou o scheduler.

O carregador RON é estrito, inclusive na desserialização direta via serde,
rejeita duplicatas e omissões, identidades incompatíveis (validadas junto ao
rig), parâmetros não finitos, prioridades contraditórias com a especialização,
e tentativas de declarar certificação ou temperamento dentro do perfil.

## Metas iniciais, não medições de espécies

| Campo | Phidippus regius | Trochosa ruricola | Latrodectus occidentalis |
|---|---:|---:|---:|
| Creep BL/s | 0.09 | 0.09 | 0.06 |
| Walk BL/s | 0.27 | 0.27 | 0.18 |
| Run BL/s | 0.90 | 1.22 | 0.45 |
| Aceleração BL/s² | 0.90 | 1.10 | 0.65 |
| Frenagem BL/s² | 0.90 | 1.10 | 0.65 |
| Giro estacionário rad/s | 0.30 | 0.30 | 0.20 |
| Giro móvel rad/s | 0.12 | 0.12 | 0.08 |
| Janela de corrida s | 8 | 15 | 3 |
| Recuperação s | 12 | 12 | 15 |

Valores de engenharia, não estimativas de fisiologia. O ponto inicial da
aranha-lobo usa a referência histórica Run 200 u/s / 164 u; Walk 45 u/s e
Creep 15 u/s servem de referência para as duas caçadoras. A viúva-negra tem
corrida limitada. Nenhuma velocidade está admitida nos novos rigs. Janela de
corrida e recuperação são alvos provisórios para instrumentação futura, não
modelo de energia. Frenagem e aceleração são campos distintos ainda que o
motor legado use o mesmo limite nos dois sentidos.

`GroundTargets::canonical` usa as unidades H2.2; a saída é apenas dimensional.
`FunctionalProfile::units_for` verifica identidade e comprimento do rig.
Limites angulares e tempo não são multiplicados por comprimento ou escala.
A verificação não prova a adequação do tamanho à tela; isso é responsabilidade
futura do host com R_max real. Nenhuma mudança em Scale ou R_canon.

## Especializações

- Papa-mosca: observar, espreitar, salto curto/caça/fuga; seda de segurança
  adiada. Sem teia de captura. H5 mantém alcance mínimo 2L, desejado 3L,
  experimental 5L, velocidade efetiva >=5x caminhada, desejada 10–15x,
  vantagem sobre corrida equivalente e captura ecológica real. O comparativo
  temporal inclui preparação, impulsão, voo, contato, captura e recuperação.
  Ângulo, potência, impacto e duração por modo serão calibrados no H5, não
  inventados como medidas neste estágio.
- Aranha-lobo: corrida, perseguição, bote terrestre; saltos desativados; seda
  adiada, sem teia de captura.
- Viúva-negra: teia irregular, vibração, imobilização e captura. Saltos e bote
  terrestre fora do escopo. Hipóteses H6: reserva 40 BL equivalentes de fio,
  produção 0.18 BL/s, regeneração 0.01 BL/s, fio até 4 BL, orçamento inicial
  de teia 30 BL e até 24 fios. Não representam produção biológica medida;
  custo energético, resistência, adesão, grafo e regeneração condicionada
  à alimentação são futuros. Produzir e gastar seda não é implementado aqui.

Bold, Generic e Shy continuam em `species/temperament/`; não fornecem
capacidades anatômicas nem autorizações. Os executores reais seguem pendentes.

## Validação

`bash tools/run_stage24_h23_checks.sh` executa fmt, seis testes de perfil,
Clippy com -D warnings e regressões completas. Testa correspondência com rigs,
matriz de escopo, independência da escala gráfica, rejeição de identidade
incorreta e configuração inválida, separação de temperamento e metas H5.
Sem mudança no legado, sem novas dependências. H2.4 deve avaliar dinâmica
real antes de admitir marcha/giro por espécie; H3–H8 calibram as habilidades.
