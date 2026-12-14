#!/usr/bin/env bash
set -euo pipefail
checkpoint=${1:?checkpoint R5 or R5.1 required}
species=${2:-phidippus_regius}
seed=${3:-87654321}
seconds=${R51_SECONDS:-20}
episodes=${R51_EPISODES:-128}
bin=target/release/spider-train-r51
source_commit=$(sed -n 's/^commit=//p' "$checkpoint" | sed -n '1p')
mkdir -p artifacts
out=$(mktemp -d artifacts/spider-train-r51-audit-XXXXXX)
trap 'tar -czf "$out.tar.gz" -C "$(dirname "$out")" "$(basename "$out")"; echo "archive=$out.tar.gz"' EXIT
{ git rev-parse HEAD; git status --short; sha256sum "$checkpoint"; echo "source=$source_commit species=$species seed=$seed seconds=$seconds episodes=$episodes"; } > "$out/provenance.txt"
"$bin" eval --species "$species" --checkpoint "$checkpoint" --source-commit "$source_commit" --episodes "$episodes" --seconds "$seconds" --seed "$seed" > "$out/eval.tsv" 2> "$out/eval.log"
# A bounded deterministic sample: per stratum, worst champion failure, strongest
# improvement, strongest regression, and one complete tie when available.
python3 - "$out/eval.tsv" > "$out/replays.tsv" <<'PY'
import sys
from collections import defaultdict
rows=defaultdict(list)
for line in open(sys.argv[1]):
    f=line.rstrip('\n').split('\t')
    if f[0]!='pair':continue
    l,s,seed,a,b,n=map(int,f[1:7]);rows[l,s].append((seed,a,b,n))
print('level\tsuspension\tseed\treason')
for (l,s),r in sorted(rows.items()):
    seen=set()
    for reason, subset, key in [
        ('champion-fail',[x for x in r if x[2]<x[3]],lambda x:(x[2],x[0])),
        ('improvement',[x for x in r if x[2]>x[1]],lambda x:(x[1]-x[2],x[0])),
        ('regression',[x for x in r if x[2]<x[1]],lambda x:(x[2]-x[1],x[0])),
        ('complete-tie',[x for x in r if x[1]==x[2]==x[3]],lambda x:x[0])]:
        if subset:
            seed=min(subset,key=key)[0]
            if seed not in seen: print(l,s,seed,reason,sep='\t');seen.add(seed)
PY
printf '<!doctype html><meta charset="utf-8"><title>Auditoria R5.1</title><h1>Auditoria R5.1</h1><p><a href="eval.tsv">Avaliação pareada</a> · <a href="replays.tsv">Seleção de replays</a></p><ul>\n' > "$out/index.html"
while IFS=$'\t' read -r level suspension episode_seed reason; do
  [[ $level == level ]] && continue
  flag=false; [[ $suspension == 1 ]] && flag=true
  name="l${level}-s${suspension}-${episode_seed}"
  common=(--species "$species" --checkpoint "$checkpoint" --source-commit "$source_commit" --level "$level" --suspension "$flag" --episode-seed "$episode_seed" --seconds "$seconds")
  "$bin" trace "${common[@]}" --baseline --out "$out/$name-baseline.tsv" --diagnostic "$out/$name-baseline.diag.tsv"
  "$bin" trace "${common[@]}" --out "$out/$name-champion.tsv" --diagnostic "$out/$name-champion.diag.tsv"
  python3 tools/es_r51_html.py "$out/$name.html" "$out/$name-baseline.tsv" "$out/$name-baseline.diag.tsv" "$out/$name-champion.tsv" "$out/$name-champion.diag.tsv"
  printf '<li><a href="%s.html">%s · %s</a></li>\n' "$name" "$name" "$reason" >> "$out/index.html"
done < "$out/replays.tsv"
printf '</ul>\n' >> "$out/index.html"
echo "HTML=$out/index.html"
