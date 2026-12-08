# Command line reference

`terramesh [--cache-dir DIR] [-v|-vv] <command>`

| Command | What it does |
|---|---|
| `generate` | Generate a level for an area |
| `inspect` | Read an area and write its map model as GeoJSON (for checking data) |
| `cache info` / `cache clear` | Show or delete the download and derived-data cache |

## generate

```
terramesh generate --bbox 17.100,48.138,17.118,48.150 --out out/old-town
```

| Option | Default | Meaning |
|---|---|---|
| `--bbox lon,lat,lon,lat` | required | Area as min_lon,min_lat,max_lon,max_lat (WGS84 degrees) |
| `-o, --out DIR` | required | Output directory |
| `--profile` | `godot` | `godot`, `unity`, `unreal`, `blender`: collision naming and terrain files ([engines.md](engines.md)) |
| `--quality` | `normal` | `fast`, `normal`, `high` |
| `--osm FILE` | download | Local `.osm.pbf`. Without it the smallest Geofabrik extract covering the area is downloaded and cached |
| `--overpass URL` | | Your own Overpass server instead of a `.osm.pbf` |
| `--dem FILE` | download | Local elevation GeoTIFF(s) in lon/lat; overrides `--elevation` |
| `--surface-model FILE` | none | Local surface model GeoTIFF (lidar DSM) for measured building heights: UTM, ETRS89-TM, S-JTSK Krovak or lon/lat ([ADR 0021](adr/0021-measured-building-heights.md)) |
| `--surface-epsg CODE` | from file | EPSG code of `--surface-model` when the file has none |
| `--elevation mapterhorn\|copernicus` | mapterhorn | Mapterhorn: national terrain models (1 m LiDAR in SK, AT, DE, CH, PL and more) where published, GLO-30 elsewhere; falls back to Copernicus if unreachable. Copernicus: GLO-30 only |
| `--style FILE` | built in | Style TOML overriding heights and widths ([assets/styles/default.toml](../assets/styles/default.toml)) |
| `--buffer M` | 200 | Extra data read around the area so edge features stay whole |
| `--chunk-size M` | 256 | Chunk size (chunk size / terrain spacing must be a power of two) |
| `--terrain-spacing M` | 2 | Terrain grid spacing |
| `--tile-chunks N` | auto | GLB tiles of N x N chunks; auto = one file up to 576 chunks, 16 x 16 above. 0 forces one file |
| `--instancing auto\|on\|off` | auto | Trees and props once per model with `EXT_mesh_gpu_instancing`; auto = on for `unity` and `blender`, off for `godot` (the Godot plugin turns it on) and `unreal` |
| `--canopy true\|false` | true | Trees at the positions and heights of the Meta/WRI canopy height model (about 1 m); false = random fill of mapped forests. Off with `--dem` |
| `--landcover true\|false` | true | Ground under areas OSM does not map from ESA WorldCover 10 m. Off with `--dem` |
| `--colours ortho\|defaults` | ortho | Roof colours measured from an open national orthophoto (SK, CZ, AT, CH, NL, FR, ES); only the colours are kept ([ADR 0022](adr/0022-roof-colours-from-orthophotos.md)); also the median colour of fields, lawns, parks, meadows and plazas ([ADR 0032](adr/0032-ground-colour-from-orthophotos.md)). Off with `--dem` |
| `--buildings surveyed\|osm` | surveyed | Real walls and roofs from open LoD2 data where it covers the area (NL 3DBAG, Bavaria, Switzerland; [ADR 0024](adr/0024-surveyed-lod2-buildings.md)); `osm` = extruded OSM footprints. Off with `--dem` |
| `--heights surveyed\|osm` | surveyed | Building heights measured from an open national lidar surface model downloaded for the area where one covers it (North Rhine-Westphalia, Czech Republic, Switzerland, Austria; [ADR 0030](adr/0030-downloaded-surface-models.md)); `osm` = tags and style defaults. `--surface-model` wins. Off with `--dem` |
| `--fields surveyed\|osm` | surveyed | Real field parcels and crop colours from open registers where they cover the area (Austria INVEKOS, [ADR 0026](adr/0026-surveyed-fields.md); 16 more European registers, [ADR 0031](adr/0031-harmonized-field-registers.md)), elsewhere predicted field boundaries without crops (Fields of The World, worldwide; [ADR 0029](adr/0029-global-sources.md)); `osm` = OSM landuse only. Off with `--dem` |
| `--textures cc0\|procedural` | cc0 | Bundled CC0 photo materials for roads, paving, gravel, concrete and roofs, or generated textures only (ADR 0019) |
| `--seed N` | 0 | Seed for random choices (output is deterministic for a given seed) |
| `--benchmark` | | Print per-stage timings and peak memory |
| `--benchmark-json FILE` | | Write the timings as JSON |
| `--progress` | | JSON lines on stdout (below) |
| `--debug` | | Also write debug data into `<out>/debug/` |

### Output

`level.glb` or `tiles/tile_X_Y.glb`, `instances.json`, `terrain/` (heightmaps, splatmaps),
`manifest.json`, `IMPORT.txt`, `CREDITS.txt`. The manifest lists chunks, tiles, height range,
data sources and the features skipped for bad data. `provenance` counts building heights and trees by source (`measured`, `tagged`, `mapped`,
`modelled`, `default`; [plan-fidelity.md](plan-fidelity.md)).

### Progress events

With `--progress` every line on stdout is one JSON object:

```
{"event":"stage","stage":"acquire","state":"start","ms":0}
{"event":"stage","stage":"acquire","state":"done","ms":1840}
{"event":"tile","done":3,"total":9}
```

Stages in order: `acquire`, `parse`, `mapdata`, `ground`, `chunks`, `export`. The process exits
with 0 on success; errors go to stderr.

## sources

Lists the data sources from the registry (ADR 0028). Coverage per country: [coverage.md](coverage.md).

```
terramesh sources                                   # every source
terramesh sources --bbox 17.100,48.138,17.118,48.150  # what this area uses, and why
terramesh sources --bbox ... --check                # also ask each server whether it answers
terramesh sources --markdown > docs/coverage.md     # regenerate the coverage page
```

Every place on Earth uses the global sources (OSM, terrain, land cover, canopy); regional
sources replace estimates with surveyed data inside their area. A source that needs keys is
shown as skipped when they are not set.

## Environment

| Variable | Meaning |
|---|---|
| `TERRAMESH_CACHE_DIR` | Cache directory (same as `--cache-dir`) |
| `TERRAMESH_BIN` | Used by the desktop app and the Godot plugin to find the CLI |
| `TERRAMESH_CONFIG_DIR` | Settings folder of the desktop app |
| `RUST_LOG` | Log filter, for example `terramesh=debug` |
| `CDSE_S3_ACCESS_KEY`, `CDSE_S3_SECRET_KEY` | Optional S3 keys of a free Copernicus Data Space account (dataspace.copernicus.eu, S3 credentials): turns on the leaf type of measured trees (ADR 0023) |
