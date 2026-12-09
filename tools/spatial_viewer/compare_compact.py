#!/usr/bin/env python3
"""Build B4 compact comparisons using the existing offline replay and schema."""
import argparse
import csv
import html
import json
from pathlib import Path

from build import read_frames
from compare import compare

PROFILES = ("bounded110", "compact145-110", "compact150-115", "compact155-120")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    frames = {p: read_frames(args.case / p / "poses.jsonl") for p in PROFILES}
    template = Path(__file__).with_name("viewer.html").read_text(encoding="utf-8")
    rows = [dict(profile=p, **compare(frames[PROFILES[0]], frames[p])) for p in PROFILES]
    with (args.output / "visual-comparison.csv").open("w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    for p in PROFILES:
        payload = json.dumps(frames[p], separators=(",", ":"), allow_nan=False)
        page = template.replace("__POSE_DATA__", payload, 1).replace(
            "AranhaPet · replay 3D", f"AranhaPet · {p}", 1)
        (args.output / f"{p}.html").write_text(page, encoding="utf-8")
    links = "".join(f'<li><a href="{p}.html">{p}</a> — {html.escape(str(row["invalid_legs"]))} patas inválidas (soma dos ticks)</li>'
                    for p, row in zip(PROFILES, rows))
    (args.output / "index.html").write_text(
        '<!doctype html><html lang="pt-BR"><meta charset="utf-8">'
        '<title>AranhaPet B4</title><style>body{background:#171d25;color:#eef2f7;'
        'font:16px system-ui;margin:24px}a{color:#8dd8e3}li{margin:12px}</style>'
        '<h1>B4 — Inserções anatômicas compactas</h1><p>bounded110 é o controle antigo. '
        'Os outros três perfis usam raízes reais dentro do cefalotórax; '
        'os contatos planares continuam idênticos. Falhas IK não são ocultadas.</p>'
        f'<ul>{links}</ul><a href="visual-comparison.csv">Comparação CSV</a></html>',
        encoding="utf-8")
    print(args.output / "index.html")


if __name__ == "__main__":
    main()
