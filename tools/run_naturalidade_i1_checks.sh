#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/naturalidade-i1}
mkdir -p "$out"; out=$(cd "$out" && pwd)
if [[ -e "$out/status.tsv" ]]; then echo "Choose a new output directory: $out" >&2; exit 2; fi
mkdir -p "$out/logs" "$out/gait" "$out/hunt" "$out/web" "$out/life"
: > "$out/status.tsv"
{
    git rev-parse HEAD
    git status --short
    rustc --version
    cargo --version
} > "$out/provenance.txt" 2>&1
run() {
    local name=$1; shift
    printf '\n=== %s ===\n' "$name"
    if "$@" > "$out/logs/$name.log" 2>&1; then
        printf '%s\tPASS\n' "$name" | tee -a "$out/status.tsv"
    else
        local code=$?
        printf '%s\tFAIL (%s)\n' "$name" "$code" | tee -a "$out/status.tsv"
        tail -n 30 "$out/logs/$name.log"
    fi
}
run fmt cargo fmt --all --check
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run gait-tests cargo test --locked --release -p spider-bridge --test procedural_gait
run hunt-tests cargo test --locked --release -p spider-bridge --test procedural_hunt
run web-tests cargo test --locked --release -p spider-bridge --test procedural_web
run new-tests cargo test --locked --release -p spider-bridge --test naturalidade_i1
run bridge-lib cargo test --locked --release -p spider-bridge --lib
run viewer-tests python3 -m unittest discover -s tools/spatial_viewer
run build cargo build --locked --release -p spider-bridge --example procedural_lab --example procedural_hunt --example procedural_web --example procedural_life
if grep -q $'^build\tPASS$' "$out/status.tsv"; then
    run gait target/release/examples/procedural_lab --replays "$out/gait"
    run hunt target/release/examples/procedural_hunt "$out/hunt"
    run web target/release/examples/procedural_web "$out/web"
    run life target/release/examples/procedural_life "$out/life" 60 --replay
    run metrics python3 tools/naturalidade_i1_metrics.py "$out"
    while IFS= read -r -d '' trace; do
        name=${trace#"$out/"}; name=${name//\//-}; name=${name%.jsonl}
        run "html-$name" python3 tools/spatial_viewer/build.py "$trace" "${trace%.jsonl}.html"
    done < <(find "$out/gait" "$out/hunt" "$out/web" "$out/life" -name '*.jsonl' -print0)
fi
python3 - "$out" <<'PYS'
import html, pathlib, sys, zipfile
root=pathlib.Path(sys.argv[1]); links=[]
for p in sorted(root.rglob('*.html')):
    if p.name!='index.html':
        n=p.relative_to(root).as_posix(); links.append(f'<li><a href="{html.escape(n, quote=True)}">{html.escape(n)}</a></li>')
(root/'index.html').write_text('<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>AranhaPet · Naturalidade I1</title><style>body{max-width:52rem;margin:3rem auto;padding:0 1rem;background:#151a20;color:#e9edf2;font:16px system-ui}a{color:#8ed9ce}pre{white-space:pre-wrap}li{margin:.7em}</style><h1>Naturalidade I1</h1><p>Modo natural por padrão. Diagnóstico mostra poses exatas. Os replays são resultados de laboratório, não validação biológica.</p><pre>'+html.escape((root/'status.tsv').read_text())+'</pre><ul>'+''.join(links)+'</ul></html>',encoding='utf-8')
with zipfile.ZipFile(root/'aranhapet-naturalidade-i1-resultados.zip','w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
    for p in sorted(root.rglob('*')):
        if p.is_file() and p.suffix in {'.html','.tsv','.txt','.log','.ron'}:
            z.write(p,p.relative_to(root))
PYS
cat "$out/status.tsv"
printf '\nResultados: %s\n' "$out/aranhapet-naturalidade-i1-resultados.zip"
! grep -q 'FAIL' "$out/status.tsv"
