"""Agrega a varredura do núcleo e desenha a folga mínima observada."""
import csv
import sys
from pathlib import Path

from yaw_certification import (
    PROTOCOLS, SIGNED_RATES, SPECIES, SPEEDS, envelope, moving_cap,
    publishable, validate_grid,
)

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.colors import BoundaryNorm, ListedColormap

out = Path(sys.argv[1])
with (out / "yaw_sweep.csv").open() as f:
    rows = list(csv.DictReader(f))
validate_grid(rows)
species = SPECIES
protocols = PROTOCOLS
directions = [("cw", 1), ("ccw", -1)]

def subset(name, protocol=None, v=None):
    return [r for r in rows if r["species"] == name
            and (protocol is None or r["protocol"] == protocol)
            and (v is None or float(r["v"]) == v)]

with (out / "safe_omega.csv").open("w") as f:
    w = csv.writer(f)
    w.writerow(["species","condition","v","safe_cw","safe_ccw"])
    for name in species:
        data = subset(name)
        conditions = [("rest_only",0,subset(name,"rest",0)),
                      ("stationary",0,[r for r in data if float(r["yaw_phase_v"]) == 0])]
        conditions.extend(("moving",v,[r for r in data if float(r["yaw_phase_v"]) == v])
                          for v in [15,25,35,45])
        for label,v,cases in conditions:
            w.writerow([name,label,v,*[envelope(cases,sign) for _,sign in directions]])

cmap = ListedColormap(["#bd3946","#f4ca72","#70ba9c","#b9e7d6"])
norm = BoundaryNorm([0,6,8,10,50], cmap.N)
for protocol in protocols:
    fig, axes = plt.subplots(len(species), 1, figsize=(19, 11), layout="constrained")
    signed = SIGNED_RATES
    for ax,name in zip(axes, species):
        speeds = SPEEDS
        selected = subset(name,protocol)
        cells={(float(r["v"]),float(r["omega"])):float(r["min_clearance_px"]) for r in selected}
        matrix=[[cells[v,w] for w in signed] for v in speeds]
        ax.imshow(matrix, cmap=cmap, norm=norm, aspect="auto")
        for y,line in enumerate(matrix):
            for x,value in enumerate(line):
                ax.text(x,y,f"{value:.2f}",ha="center",va="center",color="#19252d" if value>=6 else "white")
        ax.set_xticks(range(len(signed)),[f"{w:+.2f}" for w in signed])
        ax.set_yticks(range(len(speeds)),speeds)
        ax.set_ylabel("v (px/s)")
        ax.set_title(name,loc="left")
    axes[-1].set_xlabel("ω (rad/s)  ·  negativo anti-horário, positivo horário")
    title={"rest":"Partida em repouso","post_brake":"Após frenagem (v é a velocidade de aproximação)","moving":"Entrada de guinada após 120 ticks em reta"}[protocol]
    fig.suptitle(f"{title}\nFolga mínima (px)  ·  vermelho < 6  |  amarelo 6 a < 8  |  verde ≥ 8",fontsize=15)
    fig.savefig(out / f"yaw_{protocol}.png",dpi=135)
    plt.close(fig)

# A configuração publicada fica ao lado do CSV. Copiar esses arquivos para
# species/yaw constitui a adoção explícita de uma calibração.
import itertools
with (out/"safe_omega.csv").open() as f:
    safe=list(csv.DictReader(f))
tables=out/"yaw"
tables.mkdir(exist_ok=True)
for name,group in itertools.groupby(safe,key=lambda r:r["species"]):
    group=list(group)
    stationary=next(r for r in group if r["condition"]=="stationary")
    moving=[r for r in group if r["condition"]=="moving"]
    # A tabela conserva o limite de cada célula e direção. Zero não é publicável.
    if not publishable(stationary, moving):
        (tables / f"{name}.ron").unlink(missing_ok=True)
        print(f"{name}: sem tabela navegável; consulte safe_omega.csv", file=sys.stderr)
        continue
    cap = moving_cap(moving)
    cells="".join(f'        (speed: {float(r["v"])}, cw: {r["safe_cw"]}, ccw: {r["safe_ccw"]}),\n' for r in moving)
    (tables/f"{name}.ron").write_text(
        f'(\n    yaw_rate_stationary_cw: {stationary["safe_cw"]},\n'
        f'    yaw_rate_stationary_ccw: {stationary["safe_ccw"]},\n'
        f'    yaw_rate_moving_max: {cap},\n    moving: [\n{cells}    ],\n)\n')
