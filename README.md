# Terramesh

Turn any real place into a game-ready 3D level.

Terramesh reads OpenStreetMap and elevation data for an area you choose and generates terrain, roads, buildings, water and vegetation, exported as glTF for Godot, Unity, Unreal and Blender.

Status: in development, milestones M0 to M8 of [docs/plan.md](docs/plan.md) done. Architecture: [docs/architecture.md](docs/architecture.md).

## Build

```
cargo build --release
# local extract and DEM (omit --osm / --dem to download Geofabrik and Copernicus data)
target/release/terramesh generate --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf --dem fixtures/old-town.dem.tif --out out/old-town --benchmark
# map model as GeoJSON, for checking the data in QGIS or geojson.io
target/release/terramesh inspect --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf --out old-town.geojson
target/release/terramesh cache info
```

`--profile godot|unity|unreal|blender` picks collision naming and terrain files for the engine; see [docs/engines.md](docs/engines.md).
An export holds `level.glb` (chunks with terrain, roads, buildings, water, vegetation), `instances.json` (trees and props),
`terrain/` (heightmaps and splatmaps), `manifest.json`, `IMPORT.txt` and `CREDITS.txt`.
Large areas are split into `tiles/*.glb`. On a 16-thread desktop 25 km² takes about 8 s (4 s when the OSM extract is cached), 100 km² about 15 s with 1.3 GB of memory.

## Desktop app

`terramesh-app` (crate `tm-gui`): pick an area on a map, choose the engine, generate and preview in 3D. See [docs/app.md](docs/app.md).

![Desktop app](docs/screenshots/m9-app-map.jpg)

## Screenshots

![Bratislava, 100 km² in 9 tiles, Blender](docs/screenshots/m8-bratislava-100km2-tiles-blender.jpg)
![Strečno and the Váh, Blender](docs/screenshots/m6-strecno-blender.jpg)
![Bratislava old town roofs, Blender](docs/screenshots/m5-old-town-roofs-blender.jpg)
![Roads in Bratislava, Blender](docs/screenshots/m4-streets-blender.jpg)
![Bratislava, 25 km², Godot](docs/screenshots/m2-bratislava-25km2-godot.jpg)

Screenshots are made with `tools/screenshots` (Godot and Blender, scripted).

## Licence

Code: MIT OR Apache-2.0, at your option. Generated levels contain third-party data; every export writes a `CREDITS.txt` with the required attributions.

Map data © OpenStreetMap contributors (ODbL). Elevation: Copernicus DEM GLO-30 (© DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA).
