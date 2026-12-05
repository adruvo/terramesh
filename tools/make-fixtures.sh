#!/usr/bin/env bash
# Rebuild the test fixtures from source data. Needs osmium-tool and gdal-bin
# (Linux or WSL). Usage: tools/make-fixtures.sh <src-dir> <fixtures-dir>
#   <src-dir> holds slovakia-latest.osm.pbf (Geofabrik) and the Copernicus
#   GLO-30 tiles Copernicus_DSM_COG_10_<tile>_DEM.tif (s3://copernicus-dem-30m).
set -euo pipefail
src=$1; out=$2
mkdir -p "$out"
# name  bbox(min_lon,min_lat,max_lon,max_lat, includes a 300 m buffer)  dem tile
while read -r name bbox tile; do
  osmium extract --overwrite --strategy smart -b "$bbox" "$src/slovakia-latest.osm.pbf" -o "$out/$name.osm.pbf"
  IFS=, read -r x0 y0 x1 y1 <<< "$bbox"
  gdal_translate -q -projwin "$x0" "$y1" "$x1" "$y0" -co COMPRESS=DEFLATE -co PREDICTOR=3 \
    "$src/Copernicus_DSM_COG_10_${tile}_DEM.tif" "$out/$name.dem.tif"
done <<'LIST'
old-town 17.095,48.135,17.123,48.153 N48_00_E017_00
hilly-town 18.880,48.437,18.925,48.468 N48_00_E018_00
rural-river 18.835,49.157,18.895,49.193 N49_00_E018_00
LIST
ls -la "$out"
