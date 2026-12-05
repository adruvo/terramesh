# Architecture

Terramesh turns a real-world area into a game-ready 3D level. This document fixes the structure; the reasons and sources are in [research.md](research.md), the order of work in [plan.md](plan.md).

## Goals, in priority order

1. **Speed.** Generation is parallel, streaming and cached. Targets (to be confirmed by the benchmark in M0, these are goals, not measurements), on an 8-core desktop with data already cached:
   - 1 km² dense city: under 10 s
   - 25 km²: under 2 min
   - peak RAM under 4 GB for 25 km², bounded for any size
2. **Looks good in an engine**: roads with real junctions, roofs from OSM tags, terrain that fits roads and water, vegetation.
3. **Engine-agnostic**: Godot, Unity, Unreal and Blender through glTF plus per-engine profiles.
4. **Offline and licence-clean**: works without network after download, writes the credits automatically.
5. **Deterministic**: the same input and settings give byte-identical output.

## Platforms

Windows, Linux and macOS (Intel and Apple Silicon) are all first-class: every milestone is tested on all three, CI builds and tests on all three, and releases ship packages for all three. No platform-specific code in the core; file paths, cache dirs and memory checks go through cross-platform crates (`dirs`, `sysinfo`).

## Non-goals for 1.0

- Runtime streaming of the whole planet (we generate files, the engine loads them).
- Photorealistic facades from imagery; we use procedural and CC0 textures.
- Interiors, traffic simulation, gameplay logic.
- Editing OSM data upstream.

## Workspace layout

```
crates/
  tm-core        shared types: Bbox, LatLon, local coordinates, Projection, Chunk grid, Settings, errors, credits registry
  tm-cache       on-disk cache (postcard + lz4, ADR 0002), cache dir and TTL, HTTP download with resume (ureq)
  tm-osm         PBF reading (osmpbf, two-pass bbox filter), Geofabrik extract picker, optional Overpass client, multipolygon assembly
  tm-elevation   providers: Mapterhorn terrain tiles, Copernicus GLO-30, local GeoTIFF; resampling, opening and canopy removal for surface models (ADR 0014)
  tm-landcover   cloud-optimised GeoTIFF range reader; canopy height trees (Meta/WRI CHMv2), ESA WorldCover (ADR 0015)
  tm-mapdata     the editable middle layer: road network graph, areas, buildings, water, trees, sea from coastlines (ADR 0018); cleanup and conflation
  tm-geom        geometry builders: terrain, roads and junctions, buildings and roofs, straight skeleton, water, vegetation scatter
  tm-export      GLB writer (EXT_mesh_gpu_instancing, ADR 0013), procedural textures and the bundled CC0 photo set (assets/cc0, ADR 0019), heightmaps, splatmaps, manifest
  tm-pipeline    orchestration: stages, chunk scheduling, memory cap, progress events, benchmark timings
  terramesh      the CLI binary (clap)
  tm-gui         desktop app (Tauri 2), runs the CLI and previews the result
examples/godot/addons/terramesh   Godot editor plugin in GDScript; it runs the CLI and imports the result (ADR 0011)
styles/          regional style tables (TOML)
tools/           screenshots, determinism check, import checks, benchmark compare, CC0 asset builder
fixtures/        small test areas (.osm.pbf clips and elevation samples) for tests and benchmarks
docs/
```

Rules:
- `tm-core` has no heavy dependencies. Every other crate depends on it, none depends on the CLI or GUI.
- No async in the core. Parallelism is rayon; network is blocking ureq on worker threads.
- No C dependencies in the default build except meshopt (C++, compiled by cargo). No proj, no gdal.
- Each crate stays below about 5k lines per file-area; builders are split per feature (one file per roof shape and so on).

## Pipeline

```
 bbox + settings
      |
 [1] Acquire      tm-osm / tm-elevation / tm-landcover via tm-cache
      |           (bbox + 200 m buffer; Geofabrik PBF, DEM tiles, WorldCover; all cached)
 [2] Parse        PBF two-pass filter -> nodes, ways, relations in the buffer; multipolygons assembled
      |
 [3] MapData      project to local metres (one Projection per run), build road graph, areas, buildings,
      |           repair geometry (i_overlay), merge dual carriageways, conflate optional Overture data
 [4] Ground       heightfield for the whole area at target resolution; postprocess (NaN fill, outliers);
      |           conform: road corridors, junctions, water areas, river channels
 [5] Chunks       fixed world grid (256 m default). For each chunk in parallel (rayon):
      |             terrain mesh (RTIN), roads + junctions + sidewalks + markings, bridges,
      |             buildings + roofs + facades, water surfaces, vegetation and props instances
 [6] Export       per chunk: GLB (or one GLB with chunk nodes), collisions per profile;
                  whole area: heightmaps, splatmaps, instance lists, manifest.json, CREDITS.txt
```

- Stages 1-4 are global but parallel inside (tiles of the DEM, blobs of the PBF).
- Stage 5 is embarrassingly parallel. The number of chunks in flight is capped by free RAM (Arnis approach). Finished chunks are written and dropped immediately.
- Every stage reports timings and peak memory to `tm-pipeline`; `terramesh --benchmark` prints them, and CI compares them on every PR.

## Key data decisions

### Coordinates
- One `Projection` per run: local transverse Mercator centred on the bbox, computed in f64 metres. Error stays far below a centimetre for areas of tens of kilometres.
- Output is Y-up, right-handed, metres. Each chunk has its own origin; vertex data is f32 relative to it. `manifest.json` stores chunk offsets and the projection so tools can place chunks and convert back to lat/lon.

### MapData (middle layer)
Typed, engine-independent model between raw OSM and meshes:
- `RoadNetwork`: petgraph graph; edges carry class, width, lanes, sidewalks, layer, bridge/tunnel, surface, oneway; nodes become junctions.
- `Building` with optional `BuildingPart`s: footprint polygon with holes, heights, roof shape, direction, colours and materials.
- `Area`: landuse, natural, leisure, water polygons with a class.
- `Waterway`, `Barrier`, `PointFeature` (tree, lamp, bench...).
- Every element keeps its OSM id only for determinism and debug output, never written to the default export.
- Serialisable (serde; cached as postcard + lz4, see ADR 0002) so it can be cached, inspected, and later edited in the GUI (Arnis users asked for this, issues #400 and #274).

### Defaults
Missing tags are the normal case (only about 5% of buildings have a height). Defaults live in one data file per region style (`assets/styles/default.toml`): building heights by type, roof shapes by type and area, road widths and lanes by class, sidewalk rules, tree spacing. Users can override them.

### Terrain
- Heightfield first, mesh second. Conforming (roads, water) edits the raster, so it is fast and simple.
- RTIN per chunk with forced full-resolution borders (no seams) and normals from the full-resolution field. Delatin as `--quality high`.
- Ground colour is a per-chunk texture (1 m per pixel) rasterised from areas, roads and building footprints, not vertex colours (ADR 0003).
- Elevation priority: local GeoTIFF/LiDAR if given, else Mapterhorn tiles (national terrain models where published, GLO-30 elsewhere; credits from its coverage index), else Copernicus GLO-30 (ADR 0014). AWS Terrarium is not used: Mapterhorn covers the same ground with newer data.

### Roads
- Width from `width`, `lanes`, class defaults; tag interpretation ported from osm2streets (Apache-2.0, with attribution).
- Ribbons generated directly with miter joins and arc-length UVs; junction polygons from neighbouring edge intersections, roads trimmed to them.
- Bridges get decks, sides and piers; tunnels keep a smooth grade and only get portals.

### Buildings and roofs
- Walls by extrusion, UVs in metres snapped to whole window bays, texture variant chosen by hash of the id.
- Roof builders per Simple 3D Buildings shape. Straight skeleton (evaluated crate or own implementation, never GPL code) for hipped and complex shapes; ridge split for gabled; validated fallback chain down to flat.

### Vegetation and props
- Forest and wood areas: deterministic jittered grid per chunk, rejected against an occupancy raster (roads, buildings, water).
- `natural=tree`, `tree_row`, `highway=street_lamp` first; generated street trees and lamps by spacing rules.
- Output as instances: shared meshes in GLB, `EXT_mesh_gpu_instancing` only in profiles that support it, plus `instances.json` for engine-native systems (Godot MultiMesh, Unity terrain trees, Unreal Foliage).

## Export profiles

| Profile | Mesh | Instancing | Collision | Terrain extras |
|---|---|---|---|---|
| `godot` | plain GLB, no compression | shared meshes + instances.json | `-col` / `-colonly` suffixes | EXR + R16 for Terrain3D |
| `unity` | GLB, optional meshopt | EXT_mesh_gpu_instancing | separate collider meshes | RAW 16-bit 2^n+1 + alphamaps |
| `unreal` | GLB | shared meshes + instances.json | `UCX_` convex parts per mass (Interchange attach not yet verified) | 16-bit PNG at Landscape sizes + printed Z scale |
| `blender` | GLB, optional meshopt | EXT_mesh_gpu_instancing | none | EXR |

Every export writes `CREDITS.txt` and fills `asset.copyright` in each GLB with the sources actually used (OSM, Mapterhorn sources from its coverage index, Copernicus, Meta/WRI canopy heights, ESA WorldCover).

## Caching

- Cache root: OS cache dir (`%LOCALAPPDATA%\terramesh` and so on), overridable with `--cache-dir`.
- Raw downloads (PBF extracts, DEM tiles, WorldCover tiles) are kept with a TTL; 404s are cached as negative entries.
- Derived data is cached by a hash of inputs and settings. Implemented: the clipped OSM extract per file and read box (ADR 0009), which removes the country scan on reruns. MapData and the conformed heightfield are cheap to rebuild (under 3 s for 25 km²) and are not cached yet.
- Large levels are built and written tile by tile (`tiles/*.glb`, ADR 0009), so mesh memory does not grow with the area.

## Error handling

- Library crates return `Result` with typed errors (`thiserror`); the CLI uses `anyhow`.
- A broken feature never stops a run: it is skipped, counted and reported in the summary (`skipped: 12 buildings (invalid footprint)`).
- Network failures fall back to the next provider; the run fails only when no provider can deliver required data.

## Testing and performance guards

- Unit tests per builder; property tests and fuzzing for the straight skeleton and ring assembly.
- Golden tests: small fixture areas produce manifest and mesh statistics snapshots (insta), not raw binaries.
- Determinism test: two runs, identical bytes.
- Benchmark job on every PR: fixed areas (a dense old town, a hilly suburb, a large rural area), per-stage time and peak RAM, compared with main.
- Import smoke tests: scripts that load the output in headless Godot and Blender and fail on import errors.

## GUI (decided in M9, ADR 0010)

Tauri 2 with MapLibre GL (area picking) and three.js (preview). The app runs the `terramesh` CLI as a child process with `--progress` (JSON events per stage) and serves the output folder to the preview through a custom protocol.

The GUI only drives `tm-pipeline` through its progress events; no generation logic lives in the GUI.

## Licence

Code: MIT OR Apache-2.0. Ported logic keeps attribution in `NOTICE` (osm2streets, OSM2World, Arnis where used). Bundled assets: CC0 only. Generated levels carry the data attributions above; raw OSM data is never embedded by default.
