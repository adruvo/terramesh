# Terramesh

Turn any real place into a game-ready 3D level.

Terramesh reads OpenStreetMap and elevation data for an area you choose and generates terrain, roads, buildings, water and vegetation, exported as glTF for Godot, Unity, Unreal and Blender.

![Bratislava old town, generated in about a second](docs/screenshots/orbit.gif)

Version 3.0: command line, desktop app and Godot plugin; levels built from real measured and surveyed data where it exists, with measured fidelity. [Install](docs/install.md) ·
[CLI reference](docs/cli.md) · [Engines](docs/engines.md) · [Data and licences](docs/data-and-licences.md) ·
[Architecture](docs/architecture.md) · [Plan](docs/plan.md) · [Realism plan](docs/plan-realism.md) · [Fidelity plan](docs/plan-fidelity.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

## Install

Download the installer for Windows, Linux or macOS from the [releases page](https://github.com/adruvo/terramesh/releases);
it holds the desktop app and the `terramesh` command line. See [docs/install.md](docs/install.md).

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

## Godot plugin

Copy `examples/godot/addons/terramesh/` into a Godot 4 project and enable it: a dock lets you search a place and
generate the level straight into the project, with collisions, a camera and lighting. See [examples/godot](examples/godot).

![Scene made by the Godot plugin](docs/screenshots/m10-godot-plugin-scene.jpg)

## How close to reality

Measured against independent reference data ([docs/fidelity.md](docs/fidelity.md), scripts in `tools/fidelity`).
Numbers marked *circular* compare with the same data the level was built from: they show that the
data is used correctly, not an independent error.

| What | Reference | OSM and defaults only | With open data the CLI loads |
|---|---|---|---|
| Building heights, Bratislava old town | Slovak lidar DMP 2.0 | MAE 4.55 m, 29.8 % within 2 m | `--surface-model` with a lidar surface: MAE 0.35 m, 93.5 % within 2 m (*circular*) |
| Building heights, central Rotterdam | 3DBAG LoD2 | MAE 5.45 m, 27.7 % within 2 m | surveyed LoD2 walls and roofs replace 493 of 540 buildings (*circular*) |
| Roof type (flat or pitched), Rotterdam | 3DBAG LoD2 | 71.6 % agree | surveyed roofs where LoD2 exists (NL, Bavaria, Switzerland) |
| Roof colour, Vienna / Brno / Bratislava | orthophotos | median delta E 27.2 / 33.1 / 37.2 | 1.2 / 1.0 / 1.4 (98 % within delta E 10) |
| Street trees, Vienna | city tree register | 83.9 % found within 3 m, height MAE 4.2 m | register trees: 100 %, height MAE 1.0 m (*circular*) |
| Junctions, Bratislava old town | manual review of 50 | 8 % wrong | 6 % wrong (tracks at platforms, one small gap) |
| Farmland, Austria | INVEKOS parcels | one farmland surface | real field borders and crop colours |

Nothing is invented where nothing is mapped: no generated street trees, lamps, markings or
shop fronts; markings, power lines, stops and fields appear only where mapped or surveyed.

![Fields from INVEKOS parcels, Lower Austria, Godot](docs/screenshots/m25-godot-austria-fields.png)
![Road markings, stop lines and turn arrows from OSM tags](docs/screenshots/m24-markings.jpg)

## Screenshots

![Old town, Blender example file](docs/screenshots/m10-blender-example.jpg)
![Bratislava, 100 km² in 9 tiles, Blender](docs/screenshots/m8-bratislava-100km2-tiles-blender.jpg)
![Strečno and the Váh, Blender](docs/screenshots/m6-strecno-blender.jpg)
![Bratislava old town roofs, Blender](docs/screenshots/m5-old-town-roofs-blender.jpg)
![Roads in Bratislava, Blender](docs/screenshots/m4-streets-blender.jpg)
![Bratislava, 25 km², Godot](docs/screenshots/m2-bratislava-25km2-godot.jpg)

Screenshots are made with `tools/screenshots` (Godot and Blender, scripted).

## Licence

Code: MIT OR Apache-2.0, at your option. Generated levels contain third-party data; every export writes a `CREDITS.txt` with the required attributions.

Map data © OpenStreetMap contributors (ODbL). Elevation from Mapterhorn (national terrain models, credited per area) or Copernicus DEM GLO-30; tree positions and heights from the Meta/WRI Canopy Height Map v2 and land cover from ESA WorldCover (both CC BY 4.0); surveyed LoD2 buildings from 3DBAG (NL), the Bavarian survey and swisstopo; street trees from city registers (Vienna, CC BY 4.0); optional leaf type from the Copernicus HRL Dominant Leaf Type; roof colours measured from open national orthophotos (ZBGIS, ČÚZK, basemap.at, swisstopo, PDOK, IGN, PNOA; only the colours are kept). Bundled photo materials are CC0 from ambientCG. The exact sources of a level are in its `CREDITS.txt`; see [docs/data-and-licences.md](docs/data-and-licences.md).
