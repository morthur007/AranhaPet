# AranhaPet — configurações e monitores (extensão 2)

## Contratos

- Não altera a biomecânica, ecologia, animações, protocolo APF1 ou correção de alfa.
- `--population P,T,MM,MF,C` define a população inicial de um checkpoint novo. Cada valor é inteiro não negativo; total de 1 a 8, limite do SharedLife. Exemplo: `--population 0,1,2,1,0`. Um checkpoint existente é sempre retomado, mesmo com outro argumento de população. Mortes não são repostas.
- A opção de tamanho usa a escala uniforme existente (2–16 pixels lógicos/mm, padrão 10). O habitat de uma colônia nova é calculado com base no monitor e na escala escolhidos. Para uma colônia existente, o runtime reduz a escala efetiva se necessário para caber; não altera coordenadas físicas ou redimensiona a anatomia.
- Colônias independentes são guardadas em `~/.local/state/aranhapet/world-UUID.ron` (ou `$XDG_STATE_HOME`). O perfil Original continua apontando a `world.ron`. A extensão não apaga checkpoints. Mudar de colônia solicita a parada e salvamento da antiga antes de iniciar a nova. Não há simulação em segundo plano de colônias inativas. O registro de colônias está nas configurações GSettings; não apague/reset essas configurações se desejar continuar selecionando os perfis pela interface. Faça backup de ambos.

## Monitores

- Principal: monitor marcado como primário no GNOME.
- Secundário: primeiro monitor não primário na lista do Shell. Se não existir, o runtime é encerrado com salvamento e aguarda a reconexão. Não migra silenciosamente para o primário.
- Todos: calcula o maior retângulo visível que abrange o maior número de monitores conectados pelas áreas úteis; maximiza a área entre empates. O mundo continua sendo retangular e único. Dois monitores 1920x1040 lado a lado produzem 3840x1040. Coordenadas negativas e disposição vertical são aceitas quando há contato de área útil.
- Em monitores desalinhados, usa a faixa em comum. Não há teletransporte, nem aranhas simuladas em buracos do layout. Quando as áreas úteis não são contíguas, usa apenas o principal e registra aviso no journal. A extensão não cobre as barras reservadas; uma barra entre monitores empilhados pode impedir o trânsito. Espelhamento não cria um segundo território. Com mais de dois monitores, uma configuração irregular pode não comportar todos no mesmo retângulo.
- Para usar toda a extensão de dois monitores em escala 10, escolha Todos e crie uma colônia nova. Uma antiga continua com as mesmas dimensões, é centralizada na área selecionada e pode ocupar somente parte dela. Não há migração de geometria física de checkpoints antigos. Ao restringir a um monitor, a cena é ajustada uniformemente.
- O GNOME entrega posições em pixels lógicos; com escalas fracionárias distintas, o tamanho em pixels físicos pode diferir. Não há calibração de DPI por monitor nesta etapa.
- A camada não intercepta cliques. Durante visão geral, sessão bloqueada ou fullscreen em um monitor participante, o overlay inteiro fica oculto; a simulação continua enquanto o runtime estiver ativo.

## Testes e execução

1. Execute `cargo fmt --all` e `bash tools/run_desktop_config_checks.sh` (inclui a suíte anterior e testes de configuração, população e continuidade). Node é opcional para os testes JS, não para executar a extensão.
2. Desative a extensão e execute `bash tools/install_gnome.sh`. Encerre e reabra a sessão caso o GNOME mantenha código em cache. Ative `gnome-extensions enable aranhapet@morthur007`.
3. Abra `gnome-extensions prefs aranhapet@morthur007`. Escolha monitor, escala, FPS e visibilidade. Ajuste os cinco números em Criar nova colônia e clique Criar e ativar. Para voltar, selecione a colônia Original ou outra já salva.
4. Confira `journalctl --user -b -f | grep -i aranhapet`. O runtime registra a escala efetiva, população e habitat; o Shell registra índices e coordenadas da área. Teste transição física na emenda, fullscreen, desconexão e retorno de monitor secundário.

Limites: os 8 indivíduos são o limite atual validado pelo motor, não uma opção arbitrária da interface. Alterações de população são explícitas e não adicionam/removem indivíduos de um mundo em andamento. O backend de ambiente e cursor continua reservado para a etapa 7. Testes GNOME nativos e Rust devem ser executados no Fedora; os testes de layout e cadastro JS são independentes do GNOME.
