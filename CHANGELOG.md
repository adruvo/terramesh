# Changelog

All notable changes. The format follows [Keep a Changelog](https://keepachangelog.com/), versions
follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- LoD2 buildings for North Rhine-Westphalia, Berlin, Brandenburg, Saxony,
  Mecklenburg-Vorpommern, Baden-Württemberg, Rhineland-Palatinate and Lower Saxony (state open
  data, licences in docs/data-and-licences.md).
- CityGML BuildingParts are separate surveyed buildings, so blocks split into parts match OSM
  buildings (Cologne old town 75 % -> 83 % with LoD2); parsed-LoD2 cache key v3.
- OSM buildings that OSM and the LoD2 split differently take their height from the LoD2
  building covering most of their footprint (Berlin Mitte 55 % -> 79 % of buildings with
  surveyed or measured heights, Dresden 34 % -> 59 %).
- `lod2` flag on buildings in the debug map.
- Field parcels with crops from 16 European farm registers (Slovakia, Czech Republic,
  Netherlands, Denmark, Sweden, Wallonia, German states, Lithuania, Finland, Ireland, Spain,
  Tuscany) through the Fields of The World harmonized field data (ADR 0031).
- With `--colours ortho`, fields, lawns, parks, pitches, meadows, parking and plazas take
  their median colour from the open orthophoto (ADR 0032).
- Building heights measured from downloaded national lidar surface models (`--heights`,
  North Rhine-Westphalia first): Cologne old town MAE 4.83 m -> 1.75 m, within 2 m 30 % -> 79 %
  against the state's LoD2 (ADR 0030, `tools/fidelity/heights_citygml.py`). Czech Republic from
  the ČÚZK DMP 1G point clouds: Ostrava MAE 3.26 m -> 1.38 m, within 2 m 45 % -> 79 % against
  the city's 3D building model (`tools/fidelity/heights_shp.py`). Small buildings (up to
  60 m2) are now measured too. Switzerland from swissSURFACE3D Raster where swissBUILDINGS3D
  does not match a building, and Austria from the BEV ALS DSM, read by range requests from
  the national 50 km Cloud-optimised GeoTIFFs.
- Field boundaries anywhere on Earth: Fields of The World global predictions (CC BY 4.0) read
  by range requests where no surveyed register covers the area; 98.8 % of predicted field area
  lies on real parcels in the Austrian reference (ADR 0029, `tools/fidelity/fields.py`).
- `terramesh sources`: which data sources an area uses and why, `--check` to test the servers,
  `--markdown` for the generated [coverage page](docs/coverage.md) (ADR 0028).

### Fixed

- Swiss LoD2 buildings were about 3 m too tall: swissBUILDINGS3D ground surfaces lie below
  the terrain. Buildings now stand on the lowest swissALTI3D terrain point of their footprint
  (ADR 0030); the parsed-LoD2 cache key moves to v2.
- LoD2 buildings cut at the chunk edge kept their whole surveyed mesh; cutting now runs after
  LoD2 and measured heights are applied, and a cut mass becomes a prism with its surveyed
  heights.
- Buildings reaching past the level's chunks were drawn whole and hung over the void beyond
  the terrain; they are now cut at the chunk edge with a wall along the cut. Manifest building
  counts no longer include buildings outside the chunks (old-town fixture: default heights
  1011 -> 747, tagged 1728 -> 1466; determinism hash changes).

### Changed

- One source registry (`tm_core::sources`) replaces the per-module area boxes and credit lines;
  output is unchanged.

## [3.0.0] - 2026-12-06

Levels measured against reality: fidelity report against lidar, LoD2, tree registers and
orthophotos; surveyed buildings, roof colours, trees, field parcels and street markings from open
data ([plan-fidelity.md](docs/plan-fidelity.md), [fidelity.md](docs/fidelity.md)).

### Added
- Provenance of building heights and trees in `manifest.json`; fidelity tools for building heights
  (lidar), trees (city register) and roof colours (orthophoto), `docs/fidelity.md` (ADR 0020).
- `--surface-model`: measured building heights from a local lidar surface model (UTM, ETRS89-TM,
  S-JTSK Krovak), ADR 0021.
- Real field parcels with crop colours in Austria (INVEKOS, `--fields`), coastline gaps inside
  the area no longer flood land (ADR 0026).
- Road markings from OSM tags: lane and centre lines, turn arrows from `turn:lanes`, stop lines
  at traffic signals, kerb heights; tunnel portals; power towers, poles and wires; bus stops and
  shelters; glass curtain walls; mapped chimneys (ADR 0025).
- Junctions: dual carriageway halves merge into one junction, junctions follow the slope and
  the terrain under them, paths stop at the junction edge (ADR 0025).
- Real buildings from open LoD2 data where available (Netherlands 3DBAG, Bavaria, Switzerland):
  surveyed walls and roofs replace the extruded OSM footprint; `--buildings surveyed|osm`.
- Leaf type of measured trees from the Copernicus HRL Dominant Leaf Type when free CDSE S3 keys
  are set (`CDSE_S3_ACCESS_KEY`, `CDSE_S3_SECRET_KEY`).
- City tree registers (first: Vienna): surveyed positions, genus, height and crown classes.
- COG reader: LZW and the horizontal predictor.
- Tree crowns as wide as measured (crown segmentation of the canopy model); mapped trees take
  the measured crown and, when untagged, the measured height; `instances.json` adds `crown`.
- Roof colours measured from open orthophotos (SK, CZ, AT, CH, NL, FR, ES), `--colours`, ADR 0022.

### Changed
- Default storey height 3.2 m and ground floor extra 1.5 m, fitted on lidar (ADR 0021).
- Roof materials compensate the grey texture mean, so roofs show their intended colour.

### Fixed
- Trees with a tagged `height` were 10-40 % too low.

## [2.0.0] - 2026-12-06

Levels that match the real place: measured trees, 1 m terrain, sea, real roof materials,
shop fronts and street detail only where mapped, CC0 photo materials ([plan-realism.md](docs/plan-realism.md)).

### Added
- `--instancing auto|on|off`: trees and props as `EXT_mesh_gpu_instancing` instances (ADR 0013);
  rural levels about 3x smaller, faster export, less memory. The Godot plugin imports them as
  MultiMeshes.
- Mapterhorn elevation as the default (`--elevation mapterhorn|copernicus`, ADR 0014): 1 m
  national terrain models in Slovakia, Austria, Germany, Switzerland, Poland and more, credits per
  area; Copernicus GLO-30 as fallback.
- Forest canopy removed from GLO-30 surface models.
- Trees at their real positions and heights from the Meta/WRI canopy height model (`--canopy`),
  tree species from OSM `genus`, ESA WorldCover under unmapped ground (`--landcover`), soft
  borders between natural ground classes (ADR 0015).
- Shop-front ground floors where a shop is mapped, prefab panel facades for panel-era blocks,
  roof materials (metal, copper, slate) from `roof:material` (ADR 0016).
- Walls, fences, hedges and guard rails as geometry, zebra crossings at marked crossings, traffic
  signals and bollards, all only where mapped (ADR 0017).
- Sea from `natural=coastline`, rippled water material, dry beds for intermittent streams (ADR 0018).
- Bundled CC0 photo materials (ambientCG) for roads, paving, gravel, concrete and roofs, `--textures cc0|procedural` (ADR 0019).
- Building collision as convex parts per mass instead of one box (correct L/U shapes and courtyards, and faster).
- Golden snapshot test of the old-town fixture and a property test for multipolygon ring assembly.

### Changed
- Realism pass 1 (ADR 0012): PBR facade, roof and road textures with normal and roughness maps,
  daylight scene in the Godot plugin (AgX, SSAO, SSIL, fog), Central European palettes,
  4 m road texture tiles with 25 cm setts, rounder trees at the same triangle count.

## [1.0.0] - 2026-12-05

First release.

### Command line
- `terramesh generate`: terrain, roads with junctions and bridges, buildings with roofs and
  facades, water, vegetation and props from OpenStreetMap and Copernicus GLO-30 for any bbox.
- Engine profiles for Godot 4, Unity, Unreal Engine 5 and Blender (collision naming, terrain files).
- Chunked output, GLB tiles for large areas (`--tile-chunks`), 100 km² in about 15 s on a desktop.
- Cache of downloads and parsed extracts; `terramesh cache info|clear`; `terramesh inspect` to GeoJSON.
- `--progress` JSON events, `--benchmark`, deterministic output on every OS and thread count.

### Desktop app
- Map with place search, area presets, engine and quality settings, style defaults,
  stage progress, 3D preview of the result, recent areas.

### Godot plugin
- Editor dock: search a place, generate into `res://terramesh/<name>/`, scene with collisions,
  camera, sun and sky opened automatically.

### Packages
- Windows installer and portable zip, Linux AppImage and .deb, macOS universal .dmg, Godot plugin zip.
