# Research notes

Collected on 2026-12-05 before any code was written. Facts about repositories and crates were checked with the GitHub and crates.io APIs on that day. Numbers marked "estimate" are not measured.

## 1. Why this project

- [Arnis](https://github.com/louis-e/arnis) turns real places into Minecraft worlds and has about 19k stars. The demand for "my real street in a game" is proven.
- For real game engines there is no open, engine-agnostic tool that produces a complete level (terrain, roads, buildings, water, vegetation):
  - [GeoScape](https://geoscape.unrealtools.com/) is paid and Unreal-only, with simple extrusions.
  - [Cesium for Unreal/Unity](https://github.com/CesiumGS/cesium-unreal) streams 3D Tiles at runtime; it is not an editable offline level, and Google tiles may not be cached or exported ([policy](https://developers.google.com/maps/documentation/tile/policies)).
  - [Blosm](https://github.com/vvoovv/blosm) is a Blender add-on (GPL-3, freemium).
  - Heightmap generators ([heightmap-level-generator](https://github.com/m-w-marker/heightmap-level-generator), [unrealheightmap](https://github.com/manticorp/unrealheightmap)) produce terrain only.
  - [godot-openstreetmap](https://github.com/RodZill4/godot-openstreetmap) (237 stars) has had no commit since 2024.

## 2. Prior art and what we take from it

### Arnis (Rust, Apache-2.0)
- About 383k lines in one crate; `buildings.rs` alone has 34.5k lines. We avoid the monolith and use a workspace.
- Seven fixed pipeline stages: fetch, parse, elevation and land cover, process, generate area, ground, save.
- **Overpass got the project banned twice** from overpass-api.de ([#1347](https://github.com/louis-e/arnis/issues/1347), [#795](https://github.com/louis-e/arnis/issues/795)). Default input is now a PMTiles archive per continent, with Geofabrik PBF as an option (`src/osm_pbf.rs`): pick the smallest extract covering the bbox, download once, cache the clipped area.
- Elevation: Mapterhorn Terrarium tiles with parent-tile fallback and a negative 404 cache, AWS Terrarium as backup, local LAZ. Postprocessing fills NaNs, removes outliers and repairs "water on slope" artefacts; contour-aligned noise hides coarse-DEM stair steps.
- Overture buildings fill OSM gaps and missing heights, never overwriting OSM tags.
- One projection object per run so stages cannot disagree.
- Work split into tiles on a grid fixed to the world, concurrency capped by free RAM, results streamed to disk; mimalloc and thin LTO.
- CI runs a benchmark on every PR (fixed Munich bbox, per-phase timings, peak RAM). We copy this from day one.
- User complaints: large regions stalling ([#705](https://github.com/louis-e/arnis/issues/705)), elevation quality (#66, #1064 with about 30 comments each), wish for an editable middle layer between OSM and output (#400, #274).

### OSM2World (Java, MIT since 2026-02-13)
- Textures and models in [OSM2World-default-style](https://github.com/tordanik/OSM2World-default-style) are **CC0**: usable as our first asset base.
- Pipeline: OSM to `MapData` (topology, overlaps), then about 23 world modules (roads, buildings, water, trees, bridges...), elevation, attachment, output.
- Terrain is triangulated together with surface areas, so roads and landuse share edges with the terrain: no z-fighting decals.
- Junctions: `NetworkCalculator` and `JunctionNodeWorldObject` build junction polygons from left/right interface points.
- 25 roof classes, but **no straight skeleton**; hipped and gabled roofs come from one ridge line, so L-shaped gabled buildings break ([#14](https://github.com/tordanik/OSM2World/issues/14)).
- glTF output with LOD0-LOD4 per mesh and `KHR_mesh_quantization`.

### Streets GL (TypeScript, MIT)
- Straight skeleton for hipped and gabled roofs; but its skeleton v2 wraps **CGAL (GPL-3)** compiled to Wasm. Its v1 is pure TypeScript and MIT ([straight-skeleton](https://github.com/StrandedKitty/straight-skeleton)), a readable port source.
- `IntersectionPolygonBuilder.ts`: junction polygons from offset-line intersections, roads trimmed back.
- Most-wanted issue: "select region and export 3d model" (#74). That is exactly our product.

### Blosm (GPL-3)
- Facade grammar (PML) and Python straight skeleton. Ideas only, no code.

### osm2streets (Rust, Apache-2.0)
- Best tag-to-lanes interpreter and junction polygon algorithm in Rust, but not on crates.io, depends on git-pinned abstreet crates, 2-D only, last push 2025-10. **Port the logic with attribution, do not depend on it.**

## 3. Data sources

| Source | Use | Licence | Notes |
|---|---|---|---|
| [Geofabrik](https://download.geofabrik.de/) `.osm.pbf` | Primary OSM input | ODbL | Daily updates, offline after download |
| [Overpass API](https://dev.overpass-api.de/overpass-doc/en/preface/commons.html) | Small online areas, user-configured URL only | ODbL | About 10k requests/day guideline, 180 s timeout |
| [Copernicus GLO-30](https://registry.opendata.aws/copernicus-dem/) | Default elevation | Free with notice | COG on S3 without account. Surface model (trees and buildings included), some tiles withheld |
| [Mapterhorn](https://protomaps.com/blog/mapterhorn-terrain/) | High-res elevation | Per source, mostly CC BY 4.0 / PD | One planet PMTiles, 151 sources incl. **SK DMR 5.0 at 1 m**, CZ, AT. Read `attribution.json`, allowlist licences |
| [AWS Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) | Fallback elevation | Per source | Ageing data |
| [ESA WorldCover](https://esa-worldcover.org/en/data-access) | Splatmaps, vegetation density | CC BY 4.0 | 10 m, 11 classes, COG |
| [Overture Maps](https://docs.overturemaps.org/getting-data/) | Optional buildings+ (gaps, heights) | ODbL + per source | GeoParquet with bbox column |
| National LiDAR ([SK](https://www.skgeodesy.sk/geoportal-en/zbgis/als), CZ, AT) | Optional HQ mode | CC BY 4.0 | Mostly already inside Mapterhorn |

Not allowed: Google Photorealistic 3D Tiles (no caching or offline use), EOX s2cloudless 2018+ (non-commercial).

**ODbL:** a GLB of meshes is very likely a Produced Work ([OSMF guideline](https://osmfoundation.org/wiki/Licence/Community_Guidelines/Produced_Work_-_Guideline)): attribution required, the game keeps its own licence. Do **not** embed raw OSM tags, ids or vector geometry by default; that could make the output a derivative database (share-alike). Opt-in debug metadata only, with a warning.

**Tag coverage** (taginfo, 2026-12-05): 716M buildings but only 28M `height` and 44M `building:levels` (about 4-6%), 9.9M `roof:shape`; 271M highway ways, 20M `lanes`, 4M `width`; 35M `natural=tree`. Defaults decide how most of the world looks.

## 4. Export targets

| Target | Supported | Not supported / unverified |
|---|---|---|
| Godot 4 | KHR_texture_transform, lights, unlit, physics (OMI/KHR) | **No Draco, meshopt, mesh_quantization, EXT_mesh_gpu_instancing** |
| Unity glTFast | EXT_mesh_gpu_instancing, quantization, Draco, meshopt | No LOD import |
| Unreal 5 Interchange | Import extension list not documented | Must be tested, incl. `UCX_` collisions |
| Blender | Draco, meshopt, instancing, quantization | - |

Sources: [Godot gltf_document.cpp](https://github.com/godotengine/godot/blob/master/modules/gltf/gltf_document.cpp), [glTFast features](https://docs.unity3d.com/Packages/com.unity.cloud.gltfast@6.14/manual/features.html), [Unreal glTF](https://dev.epicgames.com/documentation/en-us/unreal-engine/gltf-file-format-support-in-unreal-engine), [Godot import suffixes](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/importing_3d_scenes/node_type_customization.html).

Engine terrain formats: Unreal Landscape 16-bit PNG/R16 at 1009/2017/4033/8129 ([guide](https://dev.epicgames.com/documentation/en-us/unreal-engine/landscape-technical-guide-in-unreal-engine)); Unity RAW 16-bit at 2^n+1 ([docs](https://docs.unity.com/en-us/engine/current/manual/creating-environments/script-terrain/terrain-heightmaps)); Godot Terrain3D EXR or R16, not 16-bit PNG ([docs](https://terrain3d.readthedocs.io/en/stable/docs/import_export.html)).

## 5. Algorithms

- **Roads:** graph split at shared nodes; width from `width`, then `lanes` x 3.25 m (3.5 m motorway/trunk), then class defaults; ribbons generated directly with miter normals (clean quads and UVs); junction polygons by intersecting neighbouring road edges and trimming (osm2streets `intersection_polygon`, Streets GL, OSM2World). Dual carriageways and short connectors need merge/collapse transforms (osm2streets). Ramps: 1-D profile smoothing with grade clamp.
- **Terrain conforming:** edit the heightfield (rasterise road corridors, smoothstep embankments at 1:1.5), then mesh. Bridges flatten only abutments, tunnels leave terrain. Water areas lowered, rivers carved with monotonic bed. Low-pass road profiles against DEM noise.
- **Terrain meshing:** RTIN/Martini per (2^k+1)^2 chunk (about 1-5 ms per 257x257, estimate) as default; Delatin for quality mode; full-resolution borders or skirts against seams; normals from full-resolution heightfield.
- **Roofs:** one builder per [Simple 3D Buildings](https://wiki.openstreetmap.org/wiki/Simple_3D_Buildings) shape. Straight skeleton needed for good hipped roofs on non-rectangular footprints. Candidate crate [geo-straight-skeleton](https://github.com/Arinko-inc/geo-straight-skeleton) (MIT/Apache, created 2026-10, 0 stars, claims CGAL-checked on 153 inputs): evaluate and fuzz; otherwise own Felkel-Obdrzalek implementation. GPL options (`straight-skeleton` crate, CGAL, surfer2) and LGPL polyskel are excluded. Gabled: ridge split along `roof:direction` or the minimum-area rectangle axis. Fallback chain: clean, skeleton, validate, simplify and retry, pyramidal, flat; cap by vertex count.
- **Vegetation:** jittered grid seeded per tile (deterministic, no border artefacts) or Poisson disk; rejection against an occupancy raster; street trees and lamps by spacing rules away from junctions.
- **Robustness:** osmium-style ring assembly, i_overlay to fix self-intersections, per-feature errors skip the feature, sorted iteration and seeded RNG (ChaCha8 from seed + OSM id) for deterministic output, load bbox plus 200 m buffer then clip.

## 6. Crates (checked 2026-12-05)

| Stage | Pick | Notes |
|---|---|---|
| PBF | osmpbf 0.3.8 | Parallel blob decode, mmap. Not osmpbfreader (WTFPL) |
| Overpass | own thin client on ureq | Existing crates are toys |
| Multipolygons | own ring assembler | No maintained crate |
| Spatial index | rstar 0.14 / geo-index 0.4 | |
| Geometry | geo 0.34, geo-types 0.7 | |
| Boolean ops, stroke | i_overlay 9.2 | Used by geo |
| Projection | own local transverse Mercator in f64 | proj4rs optional; not `proj` (C dependency) |
| Triangulation | earcut 0.4 (georust) | earcutr is archived |
| Constrained Delaunay | spade 2.15 | Quality mode |
| Straight skeleton | evaluate geo-straight-skeleton, else own | See above |
| GeoTIFF/COG | tiff 0.11 (+ async-tiff for range reads) | Not gdal |
| Terrarium tiles | png / image-webp | |
| Math | glam 0.34 | |
| Mesh optimise, LOD | meshopt 0.7 | Needs C++ compiler |
| glTF | gltf-json types + own GLB writer | gltf last released 2024-05 |
| Parallelism | rayon 1.12 | No async in core |
| mmap | memmap2 0.9 | |
| Cache | rkyv 0.8 + zstd | Not bincode (archived on GitHub) |
| HTTP | ureq 3.5 | |
| CLI, logs, progress | clap 4.6, tracing, indicatif | |
| Tests, benches | insta 1.49, criterion 0.8 | |
| Godot plugin | godot (gdext) 0.5.6 | MPL-2.0: isolate in the plugin crate |
| GUI options | Tauri 2.13 (+MapLibre, three.js) or Bevy 0.20 / egui + walkers 0.68 | Decided by measurement in milestone M9 |
