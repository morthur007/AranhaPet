#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/intervencao4.5}
mkdir -p "$out"
out=$(cd "$out" && pwd)

cargo test --locked -p spider-brain --test experience
cargo test --locked -p spider-bridge --lib --test procedural_gait --test procedural_hunt --test procedural_web
python3 -m unittest discover -s tools/spatial_viewer
cargo build --locked --release -p spider-bridge --example procedural_life
runner=(cargo run --locked --release -p spider-bridge --example procedural_life --)
"${runner[@]}" "$out/recursos" 120 --replay --legacy-web &
fed=$!
"${runner[@]}" "$out/escassez" 135 --no-prey --replay --legacy-web &
scarce=$!
"${runner[@]}" "$out/presas-raras" 125 --prey-spacing 4 --legacy-web &
sparse=$!
status=0
wait "$fed" || status=$?
wait "$scarce" || status=$?
wait "$sparse" || status=$?
if (( status != 0 )); then exit "$status"; fi
"${runner[@]}" "$out/retomada" 12 --resume "$out/recursos/individuals.ron"
"${runner[@]}" "$out/mortes-retomadas" 5 --resume "$out/escassez/individuals.ron"

python3 - "$out" <<'PY'
import csv
import sys
from pathlib import Path

root = Path(sys.argv[1])
def rows(scenario):
    with (root / scenario / 'survival.tsv').open() as stream:
        return list(csv.DictReader(stream, delimiter='\t'))

fed, scarce, resumed, dead_resumed = map(rows, ('recursos', 'escassez', 'retomada', 'mortes-retomadas'))
assert all(not row['death'] and int(row['meals']) >= 2 for row in fed[-3:]), fed[-3:]
assert all(row['death'] == 'Starvation' and row['health'] == '0.0000' and row['meals'] == '0'
           for row in scarce[-3:]), scarce[-3:]
assert fed[-3:] == resumed[:3]
assert scarce[-3:] == dead_resumed[:3]
assert [{k:v for k,v in row.items() if k not in ('seconds', 'day_fraction')} for row in dead_resumed[:3]] == [
    {k:v for k,v in row.items() if k not in ('seconds', 'day_fraction')} for row in dead_resumed[-3:]]
for title, records in [('Recursos', fed), ('Escassez', scarce), ('Presas raras', rows('presas-raras'))]:
    for row in records[-3:]:
        print(title, row['species'], 'refeições', row['meals'], 'saúde', row['health'],
              row['death'], row['death_seconds'])
PY

for scenario in recursos escassez; do
    for species in phidippus_regius trochosa_ruricola latrodectus_occidentalis; do
        python3 tools/spatial_viewer/build.py "$out/$scenario/$species.jsonl" "$out/$scenario-$species.html"
    done
    cp "$out/$scenario/survival.tsv" "$out/$scenario.tsv"
done
cp "$out/retomada/survival.tsv" "$out/retomada.tsv"
cp "$out/presas-raras/survival.tsv" "$out/presas-raras.tsv"

cat >"$out/index.html" <<'HTML'
<!doctype html>
<html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AranhaPet · Vida contínua</title>
<style>
body{background:#161a20;color:#e9edf2;font:17px/1.55 system-ui;max-width:46rem;margin:40px auto;padding:0 20px}
a{color:#85d4cb}td,th{text-align:left;padding:6px 24px 6px 0}
</style>
<h1>Vida contínua</h1>
<p>Compare os mesmos três indivíduos em duas condições de laboratório. O replay mostra saúde, necessidades, refeições e a causa da morte quando ela ocorre.</p>
<table>
<tr><th>Espécie</th><th>Com presas e água</th><th>Com água, sem presas</th></tr>
<tr><td>Papa-moscas</td><td><a href="recursos-phidippus_regius.html">120 s</a></td><td><a href="escassez-phidippus_regius.html">135 s</a></td></tr>
<tr><td>Aranha-lobo</td><td><a href="recursos-trochosa_ruricola.html">120 s</a></td><td><a href="escassez-trochosa_ruricola.html">135 s</a></td></tr>
<tr><td>Viúva-negra</td><td><a href="recursos-latrodectus_occidentalis.html">120 s</a></td><td><a href="escassez-latrodectus_occidentalis.html">135 s</a></td></tr>
</table>
<p><a href="recursos.tsv">Resultados com recursos</a> · <a href="escassez.tsv">Resultados da escassez</a> · <a href="presas-raras.tsv">Presas raras</a> · <a href="retomada.tsv">Retomada do checkpoint</a></p>
</html>
HTML
(
    cd "$out"
    python3 -m zipfile -c aranhapet-4.5-vida-continua.zip index.html recursos.tsv escassez.tsv presas-raras.tsv retomada.tsv \
      {recursos,escassez}-{phidippus_regius,trochosa_ruricola,latrodectus_occidentalis}.html
)
