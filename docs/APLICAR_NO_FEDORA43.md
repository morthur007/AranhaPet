# Aplicar a revisão do Estágio 2 v2 no Fedora Linux 43

Este pacote é um candidato atualizado da Parte A. Ele mantém `foot_lookahead: 0.18`, aplica a geometria B (`l1=90`, `l2=80`) à espécie `generic`, inclui testes para o alcance mínimo da IK, acrescenta fase e folga aos relatórios Rust e registra explicitamente o comando Proptest no log.

> O pacote não contém `.git`. A aplicação abaixo copia os arquivos de código/documentação para o clone existente e preserva o diretório `.git` do usuário. Faça isso numa branch limpa e mantenha um backup.

## 1. Preparar o clone existente

```bash
cd ~/Documentos/spider
git status --short
```

Se houver alterações próprias não commitadas, faça commit ou backup antes de prosseguir. Depois crie uma branch de trabalho:

```bash
git switch -c estagio2-v2-opcao-b
```

## 2. Aplicar os arquivos do pacote

Supondo que o ZIP esteja em `~/Downloads`:

```bash
unzip -o ~/Downloads/spider-estagio2-v2-opcao-b.zip -d ~/Documentos/spider
```

O ZIP tem os arquivos do projeto na raiz e não inclui `.git`; portanto, o repositório Git local permanece no lugar.

## 3. Confirmar a toolchain

```bash
source "$HOME/.cargo/env"
rustc --version
cargo --version
rustup show active-toolchain
```

O projeto fixa Rust 1.100.1 em `rust-toolchain.toml`.

## 4. Executar a validação completa

A forma recomendada é deixar o script executar cada passo e guardar os logs separados:

```bash
chmod +x tools/run_stage2_checks.sh
./tools/run_stage2_checks.sh
```

O log Proptest registra literalmente e executa:

```bash
PROPTEST_CASES=10000 cargo test --workspace --locked
```

O script também executa `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, renderiza os cinco cenários com `spider-render` e gera a contact sheet Rust. As referências Python são copiadas para uma pasta explicitamente separada e não são apresentadas como resultados Rust.

## 5. Encontrar e compactar os resultados

O script imprime o caminho da pasta criada. Para identificar a execução mais recente:

```bash
RUN="$(find artifacts -maxdepth 1 -type d -name 'stage2-run-*' | sort | tail -n 1)"
printf 'Resultados: %s\n' "$RUN"
find "$RUN" -maxdepth 3 -type f | sort
```

Compacte a pasta inteira:

```bash
zip -r stage2-v2-opcao-b-resultados-fedora43.zip "$RUN"
```

Anexe esse ZIP à conversa. Os arquivos mais importantes são `summary.txt`, os três logs de validação, `rust-render/contact-sheet.png`, os cinco `*_report.txt`, `rust-render/scenario-summary.csv` e `metadata/source-sha256.txt`.

## 6. O que não fazer ainda

- Não alterar snapshots automaticamente (`INSTA_UPDATE=no` já é definido pelo script).
- Não criar `golden/stage2_hashes.txt`.
- Não criar a tag `estagio2-v2`.
- Não iniciar o Estágio 3.

Esses passos só serão feitos depois de a suíte Rust desta geometria passar, os relatórios e imagens Rust serem revisados e o usuário aprovar os snapshots.
