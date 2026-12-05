# Terramesh

Turn any real place into a game-ready 3D level.

Terramesh reads OpenStreetMap and elevation data for an area you choose and generates terrain, roads, buildings, water and vegetation, exported as glTF for Godot, Unity, Unreal and Blender.

Status: early development (milestone M1 of [docs/plan.md](docs/plan.md)). Architecture: [docs/architecture.md](docs/architecture.md).

## Build

```
cargo build --release
# local extract (or omit --osm to download the smallest Geofabrik extract)
target/release/terramesh generate --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf --out out/old-town --benchmark
# map model as GeoJSON, for checking the data in QGIS or geojson.io
target/release/terramesh inspect --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf --out old-town.geojson
target/release/terramesh cache info
```

## Licence

Code: MIT OR Apache-2.0, at your option. Generated levels contain third-party data; every export writes a `CREDITS.txt` with the required attributions.

Map data © OpenStreetMap contributors (ODbL).
