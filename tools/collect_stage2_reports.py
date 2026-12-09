#!/usr/bin/env python3
"""Agrega somente os relatórios TXT produzidos pelo binário spider-render."""
from __future__ import annotations

import csv
import re
import sys
from pathlib import Path

PHASE = re.compile(
    r"Fase medida A/B: A=([0-9.]+), B=([0-9.]+), defasagem B−A=([0-9.]+)"
)
CLEARANCE = re.compile(
    r"Folga mínima entre patas vizinhas: ([0-9.]+) px; tick=(\d+); "
    r"par=([^/]+)/([^;]+); segmentos=([^/]+)/([^\n]+)"
)
HASH = re.compile(r"Hash da trajetória: ([0-9a-fA-F]{16})")
VIOLATIONS = re.compile(r"Violações: (\d+)")
STANCE = re.compile(r"Mínimo de patas em stance: (\d+)")


def main() -> int:
    if len(sys.argv) != 2:
        print("uso: collect_stage2_reports.py <pasta-rust-render>", file=sys.stderr)
        return 2
    root = Path(sys.argv[1])
    rows: list[dict[str, str]] = []
    for report_path in sorted(root.glob("*/*_report.txt")):
        content = report_path.read_text(encoding="utf-8")
        phase = PHASE.search(content)
        clearance = CLEARANCE.search(content)
        trajectory_hash = HASH.search(content)
        violations = VIOLATIONS.search(content)
        stance = STANCE.search(content)
        if not all((phase, clearance, trajectory_hash, violations, stance)):
            raise SystemExit(f"relatório Rust incompleto: {report_path}")
        rows.append({
            "scenario": report_path.parent.name,
            "phase_A": phase.group(1),
            "phase_B": phase.group(2),
            "phase_lag_B_minus_A": phase.group(3),
            "min_clearance_px": clearance.group(1),
            "clearance_tick": clearance.group(2),
            "leg_pair": f"{clearance.group(3)}/{clearance.group(4)}",
            "segment_pair": f"{clearance.group(5)}/{clearance.group(6)}",
            "min_stance": stance.group(1),
            "violations": violations.group(1),
            "trajectory_hash": trajectory_hash.group(1).lower(),
        })
    if not rows:
        raise SystemExit(f"nenhum *_report.txt encontrado em {root}")
    out = root / "scenario-summary.csv"
    with out.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(f"Relatório agregado Rust: {out} ({len(rows)} cenários)")
    for row in rows:
        print(
            f"{row['scenario']}: fase={row['phase_A']}/{row['phase_B']} "
            f"lag={row['phase_lag_B_minus_A']} folga={row['min_clearance_px']} px "
            f"tick={row['clearance_tick']} par={row['leg_pair']} "
            f"violations={row['violations']} hash={row['trajectory_hash']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
