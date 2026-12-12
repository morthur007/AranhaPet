# H3.2b-R2 fechamento e H3.3a — envelope de passada e giros

Base: `579a4dbc89aa66b1bf9c97243876a5464f0f90a3`.
Evidência: `stage24-h32b-r2-resultados-fedora43.tar.gz`,
`artifacts/stage24-h32b-qQnaer`.

## Resultado anterior

Todos os gates exceto dynamic passaram (364 testes do workspace).
O gate dynamic anterior exigia crescimento arbitrário de 20%; nenhuma
configuração da papa-mosca o atingiu. A aranha-lobo rejeitou wide-180
e superiores por cápsulas 3D, não pelo cruzamento planar. Os resultados
não provam limites físicos globais.

| Espécie | Creep: inward-wave (BL) | Maior média Walk aprovada (BL) |
|---|---:|---:|
| Phidippus regius | 0,099 | 0,183952 |
| Trochosa ruricola | 0,135 | 0,419773 |
| Latrodectus occidentalis | 0,120 | 0,400778 |

Envelope inicial: inward-wave em Creep; wide-240, wide-160, wide-240,
respectivamente, em Walk. A viúva tem a maior janela planejada aprovada
em wide-240, embora a média de deslocamento por touchdown tenha sido
maior em wide-180. Não confundir essas grandezas.

## Planejamento

A janela longitudinal calculada é distinta da passada média observada.
A interpolação usa uma amplitude em unidades canônicas entre as duas
janelas reais, não uma coleção de presets. O cap explícito continua
subordinado à interseção geométrica, à sustentação nominal, ao arco do
swing e à velocidade do pé. O ponto médio é um ensaio, não a certificação
de toda a faixa. Creep e Walk são velocidades de H2.3; Run, espreita mais
lenta e outras velocidades exigem nova validação.

Na papa-mosca a janela antiga saturou em 32,543726495 u. O critério
nominal assumia que a tetrada recém-lançada precisava suportar o COM
desde o início do swing, embora ainda não tivesse tocado o chão.
A nova hipótese de planejamento em velocidade constante desloca o início
da faixa de suporte nominal por v*T_base. O gate efetivo de COM em
TODOS os frames (partida, touchdown, parada, previsões) não é alterado.
Com os dados do R2, a busca geométrica retorna 42,543726495 u. Isso não é
uma promessa de admissibilidade. Executar no máximo dois candidatos
novos: o teto calculado e o ponto médio entre teto e controle, se
necessário. Só substituir o controle se janela E média medida aumentarem
e todos os gates passarem. Uma falha real é limite da configuração testada.

## H3.3a

Cada espécie executa: Creep mínimo, Walk máximo, ponto médio, repouso
curto, giro 90° horário, meia-volta anti-horária e dois arcos lentos
nos sentidos opostos (limite angular móvel do H2.3). Todos terminam
com Stop e estabilização. Ângulo efetivo deve coincidir com o alvo
dentro de um tick de yaw. Manter a configuração de giro de H3.2a.
O runner não repete os 300 ensaios anteriores.

Reversões em uma mesma sessão, partida de postura não neutra,
aproximação de alvo e troca de amplitude com pernas em swing ainda são
H3.3b/H3.4/H3.5. Não certificar H3 ou Run com este resultado.

## Execução

    cargo fmt --all
    bash tools/run_stage24_h33_checks.sh

Visualizar `artifacts/stage24-h33-*/index.html`.
`stride-envelope.tsv` por espécie contém extremos revalidados;
`stride-calibration/summary.tsv` contém todos os casos e medidas.
Cada ramo reprovado conserva seu replay e, quando disponível,
as previsões exatas que motivaram a rejeição.

Nenhum código de runtime de produção, anatomia, limites articulares,
margens 3D, velocidade máxima de pé ou goldens foi modificado.
