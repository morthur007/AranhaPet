# Estágio 2.2 B3 — restrições no solver e confirmação do perfil reduzido

Base remota: `0da0b76e2935cb9dac5a33fcaf253aeb7e1864eb` na branch
`stage22-biomechanics`. Não modifica gait, world, runtime, brain, eco,
goldens, sidecars atuais nem os quatro arquivos B2 que o Fedora formatou.

## Evidência B2 (Fedora, resultados anexados)

Todos os sete comandos passaram. Grid: 12/24 candidatos passaram em 2221
frames cada. Fator 1.00: 0/6; 1.05: 0/6; 1.10 e 1.15: 6/6 cada.
Para altura 32 u e flexões originais, 1.10 obteve margem mínima 11.595462255 u;
1.15 obteve 19.863867922 u. O perfil 1.15 passou 24/24 casos do mundo,
322300 frames observados, transporte em 287 ticks, alcance mínimo 19.860414055 u,
folga mínima 38.299794528 u, velocidade espacial máxima 671.062650458 u/s,
taxa máxima 427.937515186 graus/s, roll máximo 0.116806235 graus.
O perfil 1.10 ainda não passou a suíte completa; não é promovido.

## Solver limitado (opt-in)

`Shadow3D::with_constraints` antes da primeira observação. `solve_leg_bounded`
reaproveita a cadeia analítica e preserva a solução original se admissível.
Aplica os seis limites de deflexão não assinada, margem radial mínima e taxa
máxima absoluta de direção dos segmentos usando a pose anterior. Também
rejeita penetração do eixo do segmento no plano. Quando a solução nominal
viola um limite, tenta polos ±5/10/15/20 graus em torno de uma direção lateral
à pata. Seleciona o menor delta angular entre candidatos admissíveis, depois
menor deflexão do polo e ordem fixa para desempate. Não é busca contínua,
nem modelo de eixos de dobradiça. Erro `Constraint` significa que nenhuma
solução amostrada satisfaz os limites; não prova impossibilidade geométrica.
Nenhum pé ou comprimento é alterado. Não há fallback inválido nem feedback
para a marcha. Colisões entre patas, velocidade do pé e ancoragem continuam
verificadas no frame/auditor, não resolvidas por esse solver local.

Os testes unitários verificam preservação da solução nominal, recusa de
limites impossíveis e escolha de um polo alternativo com taxa muito baixa.
Os limites são os de engenharia do B2, não valores biológicos certificados.

## Protocolo pareado

`biomechanics_b3` observa quatro perfis sobre os mesmos frames e transporte:

| Perfil | Fator | Restrições no solver |
| --- | --- | --- |
| control115 | 1.15 | não |
| short110 | 1.10 | não |
| bounded110 | 1.10 | sim |
| bounded115 | 1.15 | sim |

Todos usam altura 32 u e flexões 0.18/-0.22 rad. Cada perfil restringido tem
um segundo observador independente, com igualdade integral por tick. Os
quatro devem compartilhar pose corporal, contatos XYZ e stance/swing. O
runner compara cada cenário com uma execução planar separada, incluindo
hash/métricas, ausência de violações e contagem de frames. Fuzz fixo usa as
mesmas três seeds B2, em Walk e Run. Dois ensaios motores adicionais (CW/CCW)
exercitam curvas sustentadas a 45 e 200 u/s, ±0.04 rad/s, aceleração/frenagem;
este teste direto não passa pelo governador do navegador. Cada um programa
1680 ticks + inicial. Erros preservam prefixos e não são tratados como PASS.

Gate: 26 casos (18 cenários + 6 fuzz + 2 curvas), controle 1.15 aprovado em
todos, cobertura de transporte, velocidade >=199 u/s, roll >0.15 graus,
nenhuma divergência estrutural/planar e 10000 ticks por fuzz. Prioriza
bounded110 se todos os casos passam; caso contrário bounded115 se passa.
`selected_for_review` é recomendação experimental, não altera o sidecar.
Os demais perfis podem reprovar sem esconder suas evidências. Cada linha
inclui `case_pass` (também exige o runner planar) e `passed` (auditoria
espacial). `different_frames` compara o frame completo com o perfil não
restrito de mesmo comprimento, não mede apenas alteração de geometria.
`visual-comparison.csv` mede diferenças geométricas nas poses gravadas.

## Execução no Fedora

```bash
cargo fmt --all
bash tools/run_stage22_b3_checks.sh 10000 curve-cw
```

Pode usar 1000 para ensaio curto (ainda executa os cenários completos), mas
nunca certifica a cobertura. O runner conserva logs, `comparison.csv`,
summary, issues, joints e os quatro JSONL do caso escolhido. Guarda o diff
local em `local-changes.patch` para distinguir formatação de correção funcional.
Abra `viewer/index.html`; cada perfil tem replay WebGL independente, pausa,
busca, ±1 tick e opção de visualizar encaixes reais. Compare o mesmo tick
manualmente. Os contatos não são interpolados. As linhas de encaixe são
somente diagnóstico; as elipsoides ainda não correspondem ao envelope
anatômico e não são colisores. Não há wgpu nem overlay nativo nesta fase.

Envie o diretório ARTIFACTS compactado; HTMLs individuais são reconstruíveis
pelos JSONL. Não promover sem inspeção visual e confirmação de margem,
continuidade e falhas. A próxima intervenção poderá testar realimentação
preventiva do workspace, somente depois da revisão B3. A posição XY e o
controlador motor legado continuam a autoridade.
