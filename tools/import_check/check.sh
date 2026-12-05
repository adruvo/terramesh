#!/usr/bin/env bash
# Import smoke test: load a Terramesh output directory in Godot (editor import,
# so `-col` suffixes are processed) and in Blender.
# Usage: tools/import_check/check.sh <out_dir> [godot|blender|both] [expect_collision]
# GODOT and BLENDER select the binaries.
set -euo pipefail
out="$(cd "$1" && pwd)"
what="${2:-both}"
extra="${3:-}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GODOT="${GODOT:-godot}"
BLENDER="${BLENDER:-blender}"
winpath() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
if [ "$what" != blender ]; then
  proj="$(mktemp -d)"
  cp "$here/godot/project.godot" "$here/godot/check.gd" "$proj/"
  cp "$out/level.glb" "$proj/"
  "$GODOT" --headless --path "$(winpath "$proj")" --import >/dev/null 2>&1 || true
  "$GODOT" --headless --path "$(winpath "$proj")" --script res://check.gd -- $extra
  rm -rf "$proj"
fi
if [ "$what" != godot ]; then
  "$BLENDER" -b --factory-startup --python "$(winpath "$here/blender_check.py")" -- "$(winpath "$out")" | grep blender_check
  exit "${PIPESTATUS[0]}"
fi
