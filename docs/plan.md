# Implementation plan

Goal: when this plan is finished, Terramesh is at least 90% of the 1.0 product, not a prototype. Structure: [architecture.md](architecture.md). Reasons and sources: [research.md](research.md).

## What 1.0 means

A user picks an area anywhere on Earth (map or bbox), chooses an engine, and gets in about a minute a level that imports into Godot, Unity, Unreal or Blender without manual fixes:

- terrain from the best available elevation, fitted to roads and water
- roads with widths, junctions, sidewalks, markings, bridges and tunnels
- buildings with heights, building parts, all common roof shapes, facade textures
- water, landuse surfaces, forests, street trees and lamps
- collisions, engine heightmaps and splatmaps, credits
- desktop app with map, presets, preview and progress; CLI for automation; Godot plugin
- Windows, Linux and macOS (Intel and Apple Silicon) as equal platforms, with packages for all three

The plan below delivers all of that. What is left after it (the remaining 10% or less) is listed at the end.

## Rules for every milestone

- A milestone is done only when its acceptance list passes, docs are updated and the benchmark job shows no regression above 10% without a written reason.
- Batch work, then test once (no full test run after every small change).
- Every milestone ends with screenshots of the fixture areas in Godot and Blender, committed under `docs/screenshots/`.
- Estimates are rough, for one developer with AI help, part time.

## M0 - Foundation (about 1 week) - done 2026-12-05

- Cargo workspace with the crates from the architecture (empty where not needed yet), MIT OR Apache-2.0, NOTICE.
- CI on GitHub Actions: fmt, clippy (deny warnings), tests on Windows, Linux and macOS (Apple Silicon runner; Intel Mac covered by a cross-build check). While the repository is private, macOS minutes count ten times against the free Actions quota, so the macOS job runs on main and weekly, not on every push; after going public in M10 it runs on every PR.
- Benchmark harness: `terramesh --benchmark` prints per-stage time and peak RAM; CI job runs it on fixtures and posts the comparison.
- Fixtures: three small `.osm.pbf` clips (dense old town: Bratislava Staré Mesto; hilly suburb; rural area with forest and river) plus elevation samples, under 20 MB total, with licence notes.
- `tm-core`: Bbox, LatLon, Projection (local transverse Mercator, f64), chunk grid, Settings, credits registry.
- CLI skeleton: `terramesh generate --bbox ... --out ...`, `terramesh cache info|clear`.

**Done when:** CI is green on all three OSes, the benchmark prints a table, projection round-trip tests pass under 1 mm error over 50 km.

## M1 - Data in (about 2 weeks) - done 2026-12-05

- `tm-cache`: cache dir, TTL, negative entries, resumable downloads, hash-keyed derived data.
- `tm-osm`: osmpbf two-pass bbox filter with buffer; Geofabrik index download and smallest-extract picker; optional Overpass client (only with user URL); multipolygon ring assembler.
- `tm-mapdata`: road network graph, buildings and parts, areas, waterways, point features; geometry repair with i_overlay; tag defaults loaded from `assets/styles/default.toml`.
- Debug output: `terramesh inspect` writes MapData as GeoJSON for visual checks.

**Done when:** all fixtures parse; a 25 km² area parses in under 15 s from a cached country extract (to be measured); ring assembly passes a set of broken-multipolygon cases; output is deterministic.

**Result:** all three fixtures build; Bratislava 17.07,48.12,17.14,48.165 parses in 4.4 s and builds the map model in 0.3 s (200 MB peak RAM); ring assembly tests cover reversed pieces, holes, gaps, missing members and orphan inners; a fixture test compares two full runs. Decisions in `docs/adr/0002-osm-input-and-map-model.md`.

## M2 - Terrain and first level (about 2 weeks) - done 2026-12-05

- `tm-elevation`: Copernicus GLO-30 COG range reads, Mapterhorn PMTiles reader with licence allowlist from `attribution.json`, AWS Terrarium fallback, local GeoTIFF; resampling; postprocess (NaN fill, outliers).
- `tm-geom` terrain: RTIN per chunk, full-resolution borders, normals from full field, skirts option.
- `tm-export`: own GLB writer on gltf-json types, materials, chunk nodes, manifest.json, CREDITS.txt, `asset.copyright`.
- Ground material from landuse and WorldCover as vertex colours or a simple splat texture.

**Done when:** `terramesh generate` writes a terrain GLB that imports cleanly into Godot, Unity, Unreal and Blender; no seams between chunks; first screenshots committed. **This is the first public demo.**

**Result:** 25 km² of Bratislava (440 chunks, 1.06 M triangles, 256 px ground texture per chunk) generates in 5.2 s with a cached tile, 7 s including the Copernicus download; GLBs pass the Khronos validator with no errors or warnings and import in Godot 4.7 and Blender 5.2 (`docs/screenshots/m2-*.jpg`). Unity and Unreal imports move to M9; Mapterhorn and Terrarium to M8; WorldCover to M6. See `docs/adr/0003-terrain-and-glb.md`.

## M3 - Buildings (about 2 weeks) - done 2026-12-05

- Heights from `height`, `min_height`, levels, type defaults; building parts replace outlines.
- Wall extrusion on terrain (foundation to lowest ground point), flat roofs with earcut.
- Facade UVs snapped to window bays, CC0 texture atlas (OSM2World-default-style subset), variants by id hash, colours and materials from tags.
- Simple roofs without skeleton: skillion, pyramidal, gabled and hipped on rectangular footprints (ridge method).

**Done when:** the old-town fixture looks like a town in all four tools; 10k buildings generate in under 5 s (to be measured); no building floats or sinks more than 0.5 m.

**Result:** 16,457 buildings of Bratislava build in about 0.1 s (whole 25 km² run 5.6 s); walls start at the lowest terrain along the outline and reach 0.3 m below it (unit test on a slope); the old town renders as a town in Godot and Blender (`docs/screenshots/m3-*.jpg`), Unity and Unreal checks are in M9 with the other import tests. The facade atlas is procedural and our own instead of an OSM2World-style CC0 subset. Courtyard blocks keep flat roofs until the straight skeleton in M5. See `docs/adr/0004-buildings.md`.

## M4 - Roads (about 3 weeks) - done 2026-12-05 (deferrals in ADR 0005)

- Width and lane interpretation ported from osm2streets; ribbons with miter joins and arc-length UVs.
- Junction polygons and road trimming; dual carriageway merge and short-link collapse.
- Terrain conforming: corridors, embankments, junction heights, smoothed profiles with grade clamp.
- Sidewalks with curbs, markings as textures, crossings and stop lines as decals.
- Bridges (deck, sides, piers), tunnels (portals, smooth grade), layers; railways and tram tracks as simple variants.

**Done when:** no road z-fighting or floating in fixtures; junction review of 50 random junctions in the old town with under 10% visibly wrong; roads follow hills without spikes.

**Result:** roads, sidewalks with curbs, junctions, bridges with piers, railways and trams in all fixtures; terrain conformed with grade clamp, no floating roads seen. Junction review 4 of 50 wrong (8 %) after making vehicular roads alone shape junction hulls; the dual carriageway merge, short-link collapse, crossing decals and tunnels are deferred (ADR 0005). 25 km² in 6.8 s (+21 %, accepted in ADR 0005).

## M5 - Roofs complete (about 2 weeks) - done 2026-12-05

- Evaluate `geo-straight-skeleton` with property tests and fuzzing against random and real footprints; if it fails, implement Felkel-Obdrzalek ourselves (no GPL or LGPL code).
- All Simple 3D Buildings shapes: flat, skillion, gabled, hipped, half-hipped, pyramidal, gambrel, mansard, saltbox, dome, onion, round; `roof:direction`, `roof:orientation`, roof heights and angles.
- Fallback chain with validation and vertex-count cap; default roof shape rules by building type and size.

**Done when:** fuzzing runs for 1 hour without panic; all shapes have golden tests; L-shaped gabled buildings look right (the known OSM2World failure).

## M6 - Water, landuse, vegetation (about 2 weeks) - done 2026-12-05 (WorldCover and coastline moved to M8, ADR 0007)

- Water areas with lowered terrain and a flat surface; rivers and streams carved with monotonic beds; coastline handling.
- Landuse and WorldCover splatmaps (grass, forest floor, rock, sand, urban, farmland).
- Forests: deterministic scatter per chunk with occupancy rejection; tree species by leaf type and region; street trees, tree rows, lamps, a few props (benches, bins) from OSM points.
- Instances in GLB plus `instances.json`.

**Done when:** rural fixture shows forests, fields and a river that runs downhill; tree placement is identical across runs; no trees on roads or in buildings.

## M7 - Engine profiles and export polish (about 2 weeks) - done 2026-12-05 for Godot and Blender; Unity and Unreal manual checks in M9 (ADR 0008)

- Profiles `godot`, `unity`, `unreal`, `blender` as in the architecture table.
- Collisions: terrain and roads as trimesh, buildings as simplified boxes or convex hulls, named per profile.
- Heightmaps (EXR, R16, 16-bit PNG at engine sizes) with metadata JSON; splatmaps per profile; printed import instructions (Unreal Z scale and so on).
- Optional meshopt compression and quantisation where supported; LOD meshes where useful (far terrain).
- Import smoke tests in CI: headless Godot and Blender load every fixture output.

**Done when:** a scripted import of every fixture succeeds in Godot and Blender in CI, and manually in Unity and Unreal (documented with screenshots); Unreal `UCX_` question answered and documented.

## M8 - Scale and speed (about 2 weeks) - done 2026-12-05 (ADR 0009)

- Memory-capped chunk scheduler, streaming writes, derived-data cache (re-export without regeneration).
- Profiling with the benchmark areas; optimise hot paths (SIMD-friendly layouts, fewer allocations, mimalloc, LTO).
- Large-area mode: 100 km² and more without running out of memory; split output into multiple GLB files plus manifest.
- Determinism test (byte-identical outputs) in CI.

**Done when:** the speed targets from the architecture are met or the gap is explained; 100 km² finishes on a 16 GB machine; determinism test passes.

## M9 - Desktop app (about 3 weeks) - built 2026-12-05 (ADR 0010); runs on Windows, Linux and macOS (install test, M10); only the 2-minute test with a person who has not seen the app is left (owner)

- Decision first (1-2 days): build the same preview in Tauri (three.js) and Bevy on the M8 large outputs, measure frame time, load time and binary size; record the decision in `docs/adr/`.
- Map with search and area picking, area size and time estimate, presets (city block, district, landscape), engine profile, quality options, style defaults editor.
- Progress per stage, cancel, log, summary of skipped features, open output folder.
- 3D preview with chunk loading.
- Settings stored per user; recent areas.

**Done when:** a new user can go from start to an exported level in under 2 minutes without reading docs (tested with a person who has not seen the app); app works on Windows, Linux and macOS.

## M10 - Godot plugin, packaging, docs, 1.0 release (about 2 weeks) - done, v1.0.0 released 2026-12-05 (ADR 0011)

- `tm-godot`: editor dock to pick a bbox and generate straight into the project, with collisions and MultiMesh trees set up.
- Packages: Windows installer and portable zip, Linux AppImage (plus .deb), macOS universal .dmg (Intel and Apple Silicon).
- Signing: Windows and macOS packages are unsigned at first, because Apple notarisation needs a paid developer account. The macOS install guide explains the one-time "Open anyway" step; Homebrew tap as an easier route. Notarisation can be added later if a sponsor or donation covers the fee.
- Docs: README with screenshots and GIF, user guide per engine, CLI reference, data and licence page, contribution guide.
- Example projects: one Godot scene and one Blender file built from a fixture.
- Release checklist, changelog, version 1.0.0; switch the repository to public as open source (decided by the owner on 2026-12-05: publish at M10, not earlier).

**Done when:** install from the release page and generate a level in Godot within 5 minutes on a clean machine, tested on Windows, Linux and macOS.

**Result:** the Godot plugin is GDScript (no gdext) and runs the CLI with `--progress`; tested in the Godot 4.7.2 editor on Windows: the dock generated Bratislava (1 km), waited for the import and opened the scene with collisions, camera, sun and sky (`docs/screenshots/m10-godot-plugin-scene.jpg`), and CI checks the scene builder headless. No MultiMesh: vegetation is already merged per chunk. `release.yml` builds the installers with the CLI as a Tauri sidecar (Windows NSIS and MSI, portable zip, AppImage, deb, universal dmg, plugin zip) into a draft release. Docs: install guide, CLI reference, data and licences, contributing, release checklist, changelog; `cargo deny` checks licences. The Blender example `.blend` is built by `examples/blender/build_example.py` (not stored, about 20 MB). Clean-machine test (`install-test.yml`, draft v1.0.0-rc.1, fresh GitHub runners): install the package, start the app, generate Vaduz through the Godot plugin's runner and build the scene took 54 s on Windows (NSIS), 76 s on Ubuntu 22.04 (.deb) and 62 s on macOS 26 arm64 (universal .dmg, CLI x86_64 + arm64); the Windows portable app was also run by hand. Released as v1.0.0 on 2026-12-05 after the same install test on the final packages (44 s macOS, 52 s Windows, 63 s Ubuntu).

## Total

About 25 weeks of part-time work (estimate). M2 gives the first demo, M4 the first truly useful version, M9 the full app.

## After 1.0

The next phase (realistic levels and the 1.0 debt, M11-M18) is in [plan-realism.md](plan-realism.md).

## The remaining 10% (after this plan, nice to have)

- Overture buildings+ layer and direct national LiDAR downloaders beyond what Mapterhorn covers.
- More facade styles per region, 3D landmark models (3DMR), road signs and traffic lights.
- Unity LOD-group helper script and Unreal editor plugin.
- Editing MapData in the GUI (snapping roads, fixing buildings) before generation.
- GPU acceleration of terrain conforming and meshing if profiling shows a need.
- Web version.

## Open questions

- Final project name (Terramesh is a working name).
- Whether to pay for Apple notarisation later (smoother macOS install).
