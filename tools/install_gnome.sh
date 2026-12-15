#!/usr/bin/env bash
# Local installation only. No sudo and no changes to GNOME safety settings.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
uuid=aranhapet@morthur007
shell_major=$(gnome-shell --version | grep -oE '[0-9]+' | head -1)
case "$shell_major" in 48|49) ;; *) echo "GNOME Shell $shell_major não está homologado neste pacote (alvo: 48/49)." >&2; exit 1;; esac
command -v glib-compile-schemas >/dev/null
command -v gnome-extensions >/dev/null
command -v python3 >/dev/null
for id in phidippus_regius trochosa_ruricola maratus_volans_male maratus_volans_female misumena_vatia; do
    test -f "assets/compiled/$id/atlas.png"
    test -f "assets/compiled/$id/sprites.ron"
done
test -f assets/compiled/maratus_volans_male/display.png
test -f assets/compiled/maratus_volans_male/display.ron
test -f assets/compiled/misumena_vatia/yellow.png
cargo build --locked --release -p spider-bridge --bin aranhapet-desktop --target-dir "$root/target"
data=${XDG_DATA_HOME:-$HOME/.local/share}/aranhapet
state=${XDG_STATE_HOME:-$HOME/.local/state}/aranhapet
mkdir -p "$data/assets/compiled" "$data/species" "$state"
# Keep snapshots outside the install tree. An upgrade never deletes world.ron.
chmod 700 "$state"
if gnome-extensions list --enabled | grep -Fxq "$uuid"; then
    gnome-extensions disable "$uuid"
fi
cp -a "$root/assets/compiled/." "$data/assets/compiled/"
cp -a "$root/species/." "$data/species/"
install -m 755 "$root/target/release/aranhapet-desktop" "$data/aranhapet-desktop.new"
mv -f "$data/aranhapet-desktop.new" "$data/aranhapet-desktop"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -a platforms/gnome/. "$tmp/"
glib-compile-schemas --strict "$tmp/schemas"
python3 - "$tmp" <<'PY'
import sys,zipfile
from pathlib import Path
p=Path(sys.argv[1]); z=p/'extension.zip'
with zipfile.ZipFile(z,'w',zipfile.ZIP_DEFLATED) as out:
    for f in sorted(p.rglob('*')):
        if f.is_file() and f != z: out.write(f,f.relative_to(p))
PY
gnome-extensions install --force "$tmp/extension.zip"
printf '\nInstalação local concluída. Checkpoint: %s/world.ron\n' "$state"
printf 'Ative: gnome-extensions enable %s\n' "$uuid"
printf 'Preferências: gnome-extensions prefs %s\n' "$uuid"
printf 'Se a extensão ainda não for reconhecida ou se estiver atualizando código carregado, encerre a sessão e entre novamente antes de ativá-la.\n'
