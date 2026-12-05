#!/usr/bin/env bash
# Determinism check: generate a fixture three times (cold cache, warm cache,
# one thread) and require byte-identical output files. Prints the output hash.
# Usage: tools/determinism/check.sh <terramesh binary> [fixture]
set -euo pipefail
bin="$1"
name="${2:-old-town}"
case "$name" in
  old-town) bbox=17.100,48.138,17.118,48.150 ;;
  hilly-town) bbox=18.885,48.440,18.920,48.465 ;;
  rural-river) bbox=18.840,49.160,18.890,49.190 ;;
  *) echo "unknown fixture $name" >&2; exit 2 ;;
esac
work="$(mktemp -d)"
gen() {
  "$bin" --cache-dir "$work/cache" generate --bbox "$bbox" \
    --osm "fixtures/$name.osm.pbf" --dem "fixtures/$name.dem.tif" --out "$work/$1" > /dev/null
}
gen cold
gen warm
RAYON_NUM_THREADS=1 gen single
hash() { (cd "$work/$1" && find . -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -c1-16); }
a="$(hash cold)"; b="$(hash warm)"; c="$(hash single)"
echo "determinism $name: cold $a warm $b single-thread $c"
rm -rf "$work"
[ "$a" = "$b" ] && [ "$a" = "$c" ] || { echo "outputs differ" >&2; exit 1; }
