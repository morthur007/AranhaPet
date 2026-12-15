#!/usr/bin/env python3
"""Measure native exported positions/contact transitions, not commanded speed."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median

DEMO = ("creep", "forward", "stop", "reverse", "lateral", "diagonal",
        "pivot-left", "pivot-right", "curve-right", "curve-left", "observe",
        "restart", "stop-final")


def stats(path, root):
    previous = None
    groups = {}
    for line in path.open(encoding="utf-8"):
        row = json.loads(line)
        time = row.get("life", {}).get("seconds", row["tick"] / row.get("tickRate", 240))
        # Native gait demo uses 2 s per maneuver. Others use real behavior phase.
        if path.parent.name == "gait":
            label = DEMO[min(12, max(0, int((row["tick"] - 1) / 480)))]
        else:
            label = row.get("hunt", row.get("web", {})).get("phase", "all")
        if label not in groups:
            groups[label] = dict(ticks=0, seconds=0.0, distance=0.0, peak=0.0,
                                 yaw=0.0, limited=0, issues=0, cycles=[],
                                 last_plant=[None]*8, peak_z=-math.inf,
                                 min_z=math.inf, contact_slide=0.0)
        g = groups[label]
        g["ticks"] += 1
        g["limited"] += int(row.get("limited", False))
        g["issues"] += int(row.get("issues", 0))
        g["peak_z"] = max(g["peak_z"], row["body"][2])
        g["min_z"] = min(g["min_z"], row["body"][2])
        if previous is not None:
            before, old_time, old_label = previous
            dt = time-old_time
            if dt>0 and old_label==label:
                distance=math.dist(row["body"][:2], before["body"][:2])
                g["seconds"]+=dt;g["distance"]+=distance
                g["peak"]=max(g["peak"],distance/dt)
                angle=row["angles"][0]-before["angles"][0]
                g["yaw"]+=abs(math.atan2(math.sin(angle),math.cos(angle)))
                for i,(a,b) in enumerate(zip(before["legs"],row["legs"])):
                    if a["stance"] and b["stance"] and path.parent.name=="gait":
                        g["contact_slide"]=max(g["contact_slide"],math.dist(a["target"],b["target"]))
                    if not a["stance"] and b["stance"]:
                        last=g["last_plant"][i]
                        if last is not None and time>last:
                            g["cycles"].append(1/(time-last))
                        g["last_plant"][i]=time
            elif old_label!=label:
                g["last_plant"]=[None]*8
        previous=(row,time,label)
    for label,g in groups.items():
        count=g["ticks"];duration=g["seconds"]
        # Every rig is defined at the comparative 164 u body length.
        # Displacement over sample interval is measured; life is only 60Hz.
        yield [path.relative_to(root).as_posix(), label, count, f"{duration:.4f}",
               f"{g['distance']/164:.4f}",f"{g['distance']/164/duration if duration else 0:.4f}",
               f"{g['peak']/164:.4f}",f"{math.degrees(g['yaw']):.3f}",
               f"{100*g['limited']/count:.3f}",g["issues"],len(g["cycles"]),
               f"{median(g['cycles']):.3f}" if g["cycles"] else "",
               f"{max(g['cycles']):.3f}" if g["cycles"] else "",
               f"{g['peak_z']-g['min_z']:.4f}",
               f"{g['contact_slide']:.9f}" if path.parent.name=="gait" else ""]


def main():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument("output",type=Path)
    root=ap.parse_args().output
    with (root/"metrics.tsv").open("w",encoding="utf-8",newline="") as file:
        writer=csv.writer(file,delimiter="\t")
        writer.writerow(["trace","phase","samples","seconds","distance_BL","mean_BL_s",
                         "peak_BL_s","yaw_travel_deg","limited_pct","issues_sum","cycles",
                         "median_cadence_Hz","max_cadence_Hz","body_z_range_u","max_contact_slide_u"])
        for trace in sorted(root.rglob("*.jsonl")):
            writer.writerows(stats(trace,root))

if __name__=="__main__":
    main()
