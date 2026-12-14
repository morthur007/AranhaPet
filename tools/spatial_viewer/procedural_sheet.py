#!/usr/bin/env python3
"""Render a contact sheet of sampled Rust poses from the three scripted runs."""
import argparse
import math
from pathlib import Path

from build import read_frames

SAMPLES = (
    (42, "Aproximação"), (162, "Corrida"), (245, "Freio"),
    (402, "Ré"), (522, "Lateral"), (642, "Diagonal"),
    (762, "Giro anti-horário"), (882, "Giro horário"), (1002, "Curva"),
    (1250, "Observação"), (1362, "Repartida"),
)

SPECIES = {
    "phidippus_regius": "Phidippus regius",
    "trochosa_ruricola": "Trochosa ruricola",
    "latrodectus_occidentalis": "Latrodectus occidentalis",
}


def card(frame, label):
    rig = frame["rig"]
    ox, oy, _ = frame["body"]
    yaw = frame["angles"][0]
    extent = rig["extent"] * 1.03
    # A common orientation and per-rig scale expose lateral/diagonal anchors.
    parts = [f'<svg viewBox="{-extent} {-extent} {2*extent} {2*extent}" aria-hidden="true">']
    for leg in frame["legs"]:
        if leg["joints"] is not None:
            for a, b, radius in zip(leg["joints"], leg["joints"][1:], leg["radii"]):
                parts.append(
                    f'<line x1="{a[0]-ox:.2f}" y1="{a[1]-oy:.2f}" '
                    f'x2="{b[0]-ox:.2f}" y2="{b[1]-oy:.2f}" '
                    f'stroke="#766f87" stroke-width="{2*radius:.2f}" stroke-linecap="round"/>'
                )
        x, y, _ = leg["target"]
        color = "#5ce1a2" if leg["stance"] else "#ffc878"
        if leg["joints"] is None:
            color = "#ff8e86"
        parts.append(f'<circle cx="{x-ox:.2f}" cy="{y-oy:.2f}" r="{extent*0.023:.2f}" fill="{color}"/>')
    parts.append(f'<g transform="rotate({math.degrees(yaw):.2f})">')
    for key, color in (("abdomen", "#595162"), ("prosoma", "#a89ab0")):
        center, radii = rig[key]
        parts.append(
            f'<ellipse cx="{center[0]:.2f}" cy="{center[1]:.2f}" '
            f'rx="{radii[0]:.2f}" ry="{radii[1]:.2f}" fill="{color}"/>'
        )
    parts.append('</g></svg>')
    limit = " · movimento limitado" if frame["limited"] else ""
    return (f'<article><strong>{label}</strong>{"".join(parts)}'
            f'<small>{frame["speed"]:.1f} u/s · {frame["yawRate"]:.2f} rad/s{limit}</small></article>')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    sections = []
    for key, species in SPECIES.items():
        frames = read_frames(args.directory / f"{key}.jsonl")
        cards = "".join(card(frames[tick], label) for tick, label in SAMPLES)
        sections.append(f'<section><h2>{species}</h2><div class="grid">{cards}</div></section>')
    page = '''<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Marcha procedural · poses</title>
<style>
body{margin:24px;background:#161a20;color:#ede9f2;font:15px system-ui}
h1{font-size:1.6rem}h2{font-size:1.15rem}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(155px,1fr));gap:8px}
article{background:#222631;border:1px solid #404657;border-radius:6px;padding:10px}
svg{display:block;width:100%;max-height:148px}small,p{color:#c4bed0}
</style>
<h1>Locomoção procedural</h1>
<p>Poses calculadas no Rust, vistas de cima. Verde indica apoio e âmbar indica balanço.</p>'''
    (args.directory / "poses.html").write_text(page + "".join(sections) + "</html>", encoding="utf-8")


if __name__ == "__main__":
    main()
