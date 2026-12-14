#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir=${1:-out/intervencao4.2}
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

cargo test --locked -p spider-brain --test physiology
cargo test --locked -p spider-bridge --test procedural_hunt --test procedural_web

cargo run --locked --release -p spider-bridge --example procedural_hunt -- "$out_dir/repouso" --rest-demo
cargo run --locked --release -p spider-bridge --example procedural_web -- "$out_dir/teia"
python3 tools/spatial_viewer/build.py "$out_dir/repouso/trochosa_ruricola-cricket.jsonl" "$out_dir/trochosa-repouso.html"
python3 tools/spatial_viewer/build.py "$out_dir/teia/latrodectus-teia.jsonl" "$out_dir/latrodectus-teia.html"
python3 -m unittest discover -s tools/spatial_viewer

cat >"$out_dir/index.html" <<'HTML'
<!doctype html>
<html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AranhaPet · Necessidades internas</title>
<style>
body{max-width:42rem;margin:42px auto;padding:0 20px;background:#161a20;color:#e9edf2;font:17px/1.55 system-ui}
a{color:#8acfc7}p{color:#bac5d2}li+li{margin-top:12px}
</style>
<h1>Necessidades internas</h1>
<p>Abra o painel Necessidades no replay para acompanhar a fisiologia durante cada fase.</p>
<ul>
<li><a href="trochosa-repouso.html">Aranha-lobo fatigada descansa e volta à caça</a></li>
<li><a href="latrodectus-teia.html">Viúva-negra gasta seda e reage ao rompimento</a></li>
</ul>
</html>
HTML
(
    cd "$out_dir"
    python3 -m zipfile -c aranhapet-4.2-necessidades.zip index.html trochosa-repouso.html latrodectus-teia.html
)
