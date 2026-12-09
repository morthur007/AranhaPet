#!/usr/bin/env python3
import argparse
import csv
import hashlib
import subprocess
from pathlib import Path

BASE = "4a7707eaa5752fa9088658e481cfa34b65291374"

def git(*args):
    return subprocess.check_output(["git", *args])

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--world", type=Path)
    args = p.parse_args()
    paths = [s.decode() for s in git("ls-tree", "-rz", "--name-only", BASE).split(b"\0") if s.endswith(b".ron")]
    if len(paths) != 53:
        raise SystemExit(f"expected 53 original RON, found {len(paths)}")
    for path in paths:
        old = git("show", f"{BASE}:{path}")
        new = Path(path).read_bytes()
        if hashlib.sha256(old).digest() != hashlib.sha256(new).digest():
            raise SystemExit(f"original RON changed: {path}")
    for path in git("ls-tree", "-rz", "--name-only", BASE, "golden", "snapshots").split(b"\0"):
        if not path: continue
        path = path.decode()
        if Path(path).read_bytes() != git("show", f"{BASE}:{path}"):
            raise SystemExit(f"frozen golden changed: {path}")
    print("53 original RON SHA-256 and frozen goldens/snapshots PASS")
    if args.world:
        expected = dict(line.split() for line in Path("golden/stage31_stage3_hashes.txt").read_text().splitlines() if not line.startswith("#"))
        with args.world.open() as f: rows = list(csv.DictReader(f))
        names = {r["scenario"] for r in rows}
        if len(rows) != 18 or names != {k for k in expected if not k.startswith("fuzz:")}:
            raise SystemExit("incomplete/duplicate scenario rows")
        for r in rows:
            if r["status"] != "PASS" or r["violations"] != "0" or r["hash"] != expected[r["scenario"]]:
                raise SystemExit(f"world baseline mismatch: {r['scenario']}")
        import re
        summary = args.world.with_name("suite-summary.txt").read_text()
        got = re.findall(r"fuzz_seed=(\d+) hash_a=([0-9a-f]+) hash_b=([0-9a-f]+) equal=true", summary)
        if len(got) != 3 or any(a != b or expected.get(f"fuzz:{seed}") != a for seed,a,b in got):
            raise SystemExit("fuzz baseline mismatch")
        print("18 scenario and 3 fuzz hashes PASS")

if __name__ == "__main__": main()
