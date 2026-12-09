# Spider — Estágio 3 candidato corrigido6

Esta revisão corrige três causas observadas nos relatórios do Fedora 43: fechamento diagonal de laços, oscilação do controlador após giros em vértices duros e reentrada em uma superfície cujo ponto real de apoio está ocluído.

O código do Estágio 2 em `crates/spider-core`, os hashes em `golden/stage2_hashes.txt` e a folga mínima entre patas de 6 px permanecem inalterados.

**Status:** candidato para validação. A toolchain Rust não está disponível no ambiente de preparação, portanto esta revisão não é declarada compilada nem aprovada. Consulte `docs/CORRECOES_ESTAGIO3_CORRIGIDO6.md` e `docs/APLICAR_CANDIDATO6_FEDORA43.md`; execute a validação completa no Fedora 43.
