"""Extrai os contrastes do experimento; não infere causalidade automaticamente."""
import csv
import sys
from pathlib import Path

from yaw_certification import SPECIES, validate_grid


def report(rows):
    validate_grid(rows)
    index = {(r["species"], r["protocol"], float(r["v"]), float(r["omega"])): r
             for r in rows}

    def spin(name, omega):
        return index[name, "rest", 0., omega]

    def clearance(name, omega):
        return float(spin(name, omega)["min_clearance_px"])

    lines = ["# Experimento de assimetria — giro em repouso", "",
             "Δ = folga CW − folga CCW (px).", "",
             "| Espécie | |ω| (rad/s) | CW (px) | CCW (px) | Δ (px) | Grupo inicial CW/CCW | Violações CW/CCW |",
             "|---|---:|---:|---:|---:|---|---|"]
    # Escape the vertical bars around omega in the Markdown header.
    lines[-2] = lines[-2].replace("|ω|", "abs(ω)")
    for name in SPECIES:
        for rate in (.08, .12):
            cw, ccw = spin(name, rate), spin(name, -rate)
            a, b = clearance(name, rate), clearance(name, -rate)
            lines.append(f'| {name} | {rate:.2f} | {a:.6f} | {b:.6f} | {a-b:+.6f} | '
                         f'{cw.get("initial_group", "NA")}/{ccw.get("initial_group", "NA")} | '
                         f'{cw["violations"]}/{ccw["violations"]} |')
    lines.extend(["", "## Variação dos quadris traseiros (ω = −0,12 rad/s)", "",
                  "| Aumento | Folga (px) | Ganho vs. genérica (px) | Ganho por ponto percentual (px) |",
                  "|---:|---:|---:|---:|"])
    base = clearance("generic", -.12)
    for pct in (10, 20):
        val = clearance(f"generic_wide{pct}", -.12)
        lines.append(f"| {pct}% | {val:.6f} | {val-base:+.6f} | {(val-base)/pct:+.6f} |")
    lines.extend(["", "**Conclusão causal: pendente de revisão.** Não altera a espécie ou o scheduler.",
                  "A comparação não substitui a validação de folga e de todas as invariantes."])
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    out = Path(sys.argv[1])
    with (out / "yaw_sweep.csv").open() as f:
        rows = list(csv.DictReader(f))
    (out / "yaw-asymmetry.md").write_text(report(rows), encoding="utf-8")
