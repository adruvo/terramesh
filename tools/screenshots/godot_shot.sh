#!/usr/bin/env bash
# Screenshot a GLB in Godot 4 (Forward+). Runs windowed (a small window flashes) because
# --headless uses a dummy renderer that cannot produce images.
# Usage: tools/screenshots/godot_shot.sh <in.glb> <out.png> [width height [pitch yaw [zoom [east north]]]]
# Override the Godot binary with GODOT=/path/to/godot.exe.
set -euo pipefail
if [ $# -lt 2 ]; then
  echo "usage: $0 <in.glb> <out.png> [width height [pitch yaw [zoom [east north]]]]" >&2
  exit 2
fi
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GODOT="${GODOT:-/c/Users/69/AppData/Local/Programs/Godot/Godot_v4.7.2-stable_win64/Godot_v4.7.2-stable_win64_console.exe}"
winpath() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
mkdir -p "$(dirname "$2")"
out="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
[ -f "$in" ] || { echo "godot_shot: no such file: $1" >&2; exit 1; }
proj="$(winpath "$here/godot")"
# First run only: let Godot create the project's .godot/ folder (script class cache etc.).
if [ ! -d "$here/godot/.godot" ]; then
  "$GODOT" --headless --path "$proj" --import >/dev/null 2>&1 || true
fi
rm -f "$out"
"$GODOT" --path "$proj" --resolution 640x360 -- "$(winpath "$in")" "$(winpath "$out")" "${@:3}"
[ -f "$out" ] || { echo "godot_shot: no image written" >&2; exit 1; }
