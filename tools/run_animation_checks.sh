#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-out/animation4}
frames=${2:-600}
scale=${3:-4}
mkdir -p "$out"
python3 -m unittest discover -s tools/spider_assets -v
cargo fmt --all -- --check
cargo clippy --locked -p spider-render -p spider-bridge --all-targets -- -D warnings
cargo test --locked -p spider-render
cargo build --locked --release -p spider-bridge --example textured_shared
for fixture in normal courtship jump wolf ambush; do
    cargo run --locked --release -p spider-bridge --example textured_shared -- "$out/$fixture" "$frames" "$scale" "$fixture"
    python3 tools/spider_assets/build_animation_replay.py "$out/$fixture"
done
python3 - "$out" <<'PY'
from pathlib import Path
import html,sys
root=Path(sys.argv[1]); fixtures=('normal','courtship','jump','wolf','ambush')
rows=''.join(f'<li><a href="{f}/index.html">{html.escape(f)}</a> · <a href="{f}/summary.json">telemetria</a></li>' for f in fixtures)
(root/'index.html').write_text('<!doctype html><meta charset="utf-8"><title>AranhaPet — intervenção 4</title><style>body{background:#152026;color:#e7eef2;font:18px system-ui;max-width:680px;margin:36px auto}a{color:#91d8ce}li{margin:14px 0}</style><h1>Intervenção 4</h1><p>Replays do motor real; nenhum display ou ataque foi forçado pelo renderizador. Abra a telemetria para conferir quais ações realmente aconteceram.</p><ul>'+rows+'</ul>',encoding='utf-8')
print(root/'index.html')
PY
