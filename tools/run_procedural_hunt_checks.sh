#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir=${1:-out/intervencao2}
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

cargo test --locked -p spider-bridge --test procedural_hunt
cargo run --locked --release -p spider-bridge --example procedural_hunt -- "$out_dir"
for trial in phidippus_regius-fly phidippus_regius-ant trochosa_ruricola-cricket trochosa_ruricola-caterpillar; do
    python3 tools/spatial_viewer/build.py "$out_dir/$trial.jsonl" "$out_dir/$trial.html"
done
cat > "$out_dir/index.html" <<'HTML'
<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AranhaPet · Ensaios de caça</title>
<style>
body{margin:32px auto;padding:0 20px;max-width:42rem;background:#151a23;color:#ebedf3;font:17px/1.55 system-ui}
a{color:#92daca}li+li{margin-top:10px}p{color:#cad0dd}
</style>
<h1>Salto, caça e alimentação</h1>
<p>Os replays abrem a 0,25× e param quando a alimentação termina.</p>
<ul>
<li><a href="phidippus_regius-fly.html">Papa-moscas e mosca</a></li>
<li><a href="phidippus_regius-ant.html">Papa-moscas e formiga</a></li>
<li><a href="trochosa_ruricola-cricket.html">Aranha-lobo e grilo</a></li>
<li><a href="trochosa_ruricola-caterpillar.html">Aranha-lobo e lagarta</a></li>
</ul>
HTML
(
    cd "$out_dir"
    python3 -m zipfile -c aranhapet-intervencao2-replays.zip index.html summary.tsv \
        phidippus_regius-{fly,ant}.html trochosa_ruricola-{cricket,caterpillar}.html
)
python3 -m unittest discover -s tools/spatial_viewer
cat "$out_dir/summary.tsv"
