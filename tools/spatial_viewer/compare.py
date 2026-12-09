#!/usr/bin/env python3
"""Audit paired pose traces, then build four local replay pages and an index."""
import argparse
import csv
import html
import math
from pathlib import Path

from build import read_frames

PROFILES = ("control115", "short110", "bounded110", "bounded115")


def compare(reference, candidate):
    if len(reference) != len(candidate):
        raise ValueError("different frame counts")
    stats = dict(frames=len(reference), changed_frames=0, invalid_frames=0,
                 invalid_legs=0, max_joint_delta=0.0, max_contact_delta=0.0)
    for a, b in zip(reference, candidate):
        if (a["tick"], a["body"], a["angles"]) != (b["tick"], b["body"], b["angles"]):
            raise ValueError(f"body/tick mismatch at {a['tick']}")
        changed = invalid = False
        for la, lb in zip(a["legs"], b["legs"]):
            distance = math.dist(la["target"], lb["target"])
            stats["max_contact_delta"] = max(stats["max_contact_delta"], distance)
            if distance > 1e-8 or la["stance"] != lb["stance"]:
                raise ValueError(f"contact mismatch at {a['tick']}")
            if lb["joints"] is None:
                invalid = True
                stats["invalid_legs"] += 1
            if la["joints"] != lb["joints"]:
                changed = True
            if la["joints"] is not None and lb["joints"] is not None:
                for ja, jb in zip(la["joints"], lb["joints"]):
                    stats["max_joint_delta"] = max(stats["max_joint_delta"], math.dist(ja, jb))
        stats["changed_frames"] += int(changed)
        stats["invalid_frames"] += int(invalid)
    return stats


def main():
    import json
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    frames = {p: read_frames(args.case / p / "poses.jsonl") for p in PROFILES}
    template = Path(__file__).with_name("viewer.html").read_text(encoding="utf-8")
    rows = []
    # Compare both lengths against 1.15, then isolate the solver changes.
    for ref, candidate in (("control115", "short110"), ("short110", "bounded110"),
                           ("control115", "bounded115")):
        rows.append(dict(reference=ref, candidate=candidate,
                         **compare(frames[ref], frames[candidate])))
    with (args.output / "visual-comparison.csv").open("w", newline="", encoding="utf-8") as f:
        csv_writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        csv_writer.writeheader()
        csv_writer.writerows(rows)
    for p in PROFILES:
        payload = json.dumps(frames[p], separators=(",", ":"), allow_nan=False)
        page = template.replace("__POSE_DATA__", payload, 1).replace(
            "AranhaPet · replay 3D", f"AranhaPet · {p}", 1)
        (args.output / f"{p}.html").write_text(page, encoding="utf-8")
    links = "".join(f'<li><a href="{p}.html">{p}</a></li>' for p in PROFILES)
    cols = list(rows[0])
    table = "<table><thead><tr>" + "".join(f"<th>{html.escape(c)}</th>" for c in cols)
    table += "</tr></thead><tbody>"
    for row in rows:
        table += "<tr>" + "".join(f"<td>{html.escape(str(row[c]))}</td>" for c in cols) + "</tr>"
    table += "</tbody></table>"
    # No remote assets. Individual replay pages can be opened side by side.
    index = ('<!doctype html><html lang="pt-BR"><meta charset="utf-8">'
             '<meta name="viewport" content="width=device-width,initial-scale=1">'
             '<title>AranhaPet B3 — comparação</title><style>'
             'body{background:#171d25;color:#eef2f7;font:15px system-ui;margin:24px}'
             'a{color:#8dd8e3}td,th{padding:7px;border:1px solid #44505b}'
             'table{border-collapse:collapse}li{margin:8px}</style>'
             '<h1>Comparação B3</h1><p>Mesmos ticks, corpo e contatos; '
             'diferenças geométricas e falhas de IK são preservadas. '
             'As páginas são replays independentes, sem sincronização automática. '
             'Use a busca ou os botões de tick para inspecionar o mesmo instante.</p>'
             f'<ul>{links}</ul>{table}<p>Dados: <a href="visual-comparison.csv">CSV</a>. '
             'Esta comparação não substitui os gates Rust.</p></html>')
    (args.output / "index.html").write_text(index, encoding="utf-8")
    print(f"{args.output / 'index.html'}: {len(frames[PROFILES[0]])} frames per profile")


if __name__ == "__main__":
    main()
