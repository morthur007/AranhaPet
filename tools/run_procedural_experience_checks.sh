#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir=${1:-out/intervencao4.3}
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

cargo test --locked -p spider-brain --test experience
cargo test --locked -p spider-bridge --test procedural_hunt --test procedural_web
cargo run --locked --release -p spider-bridge --example procedural_hunt -- "$out_dir/caca" --experience-demo
cargo run --locked --release -p spider-bridge --example procedural_web -- "$out_dir/teia" --experience-demo

for trial in 1 2; do
    for slug in phidippus_regius-fly trochosa_ruricola-cricket; do
        python3 tools/spatial_viewer/build.py "$out_dir/caca/$slug-$trial.jsonl" "$out_dir/$slug-$trial.html"
    done
    python3 tools/spatial_viewer/build.py "$out_dir/teia/latrodectus-teia-$trial.jsonl" "$out_dir/latrodectus-teia-$trial.html"
done

cat >"$out_dir/index.html" <<'HTML'
<!doctype html>
<html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AranhaPet · Experiência</title>
<style>
body{background:#161a20;color:#e9edf2;font:17px/1.55 system-ui;max-width:44rem;margin:40px auto;padding:0 20px}
a{color:#85d4cb}p{color:#b4c1cf}td,th{text-align:left;padding:6px 18px 6px 0}
</style>
<h1>Estratégia inata e experiência</h1>
<p>Compare as duas primeiras tentativas nas mesmas condições. O painel <strong>Decisão e experiência</strong> mostra a alternativa escolhida, as estimativas antes de agir e o resultado observado.</p>
<table>
<tr><th>Espécie</th><th>Primeiro ensaio</th><th>Ensaio seguinte</th></tr>
<tr><td>Papa-moscas</td><td><a href="phidippus_regius-fly-1.html">Abrir</a></td><td><a href="phidippus_regius-fly-2.html">Abrir</a></td></tr>
<tr><td>Aranha-lobo</td><td><a href="trochosa_ruricola-cricket-1.html">Abrir</a></td><td><a href="trochosa_ruricola-cricket-2.html">Abrir</a></td></tr>
<tr><td>Viúva-negra</td><td><a href="latrodectus-teia-1.html">Abrir</a></td><td><a href="latrodectus-teia-2.html">Abrir</a></td></tr>
</table>
<p><a href="experiencia-caca.tsv">Resultados da caça</a> · <a href="experiencia-teia.tsv">Resultados da teia</a></p>
</html>
HTML
cp "$out_dir/caca/experience.tsv" "$out_dir/experiencia-caca.tsv"
cp "$out_dir/teia/experience.tsv" "$out_dir/experiencia-teia.tsv"
(
    cd "$out_dir"
    python3 -m zipfile -c aranhapet-4.3-experiencia.zip index.html experiencia-{caca,teia}.tsv         phidippus_regius-fly-{1,2}.html trochosa_ruricola-cricket-{1,2}.html latrodectus-teia-{1,2}.html
)
python3 -m unittest discover -s tools/spatial_viewer
cat "$out_dir/experiencia-caca.tsv" "$out_dir/experiencia-teia.tsv"
