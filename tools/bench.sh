#!/usr/bin/env bash
# Run the benchmark on all fixtures and write one JSON per area.
# Usage: tools/bench.sh <terramesh-binary> <out-dir>
set -euo pipefail
bin=$1; out=$2
mkdir -p "$out"
while read -r name bbox; do
  "$bin" generate --bbox "$bbox" --osm "fixtures/$name.osm.pbf" --dem "fixtures/$name.dem.tif" --out "$out/$name" --benchmark --benchmark-json "$out/$name.json"
done <<'LIST'
old-town 17.100,48.138,17.118,48.150
hilly-town 18.885,48.440,18.920,48.465
rural-river 18.840,49.160,18.890,49.190
LIST
