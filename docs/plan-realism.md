# Plan 2: realistic levels and the 1.0 debt (M11-M18)

Owner, 2026-12-05: the level should match the real world with minimal differences. Real data wins over generated detail; nothing is invented where data exists.

Goal: levels that look like the real place from street level and from the air, while generation stays as fast as 1.0. Every gap that 1.0 deferred is either done here or written down as a decision. Sources and reasons: [research-realism.md](research-realism.md). Structure stays as in [architecture.md](architecture.md).

## Principles

- Speed first: a milestone may not slow down the benchmark fixtures by more than 10% without an ADR. Detail goes into textures, atlases and instancing first, geometry last.
- Tags win, defaults decide: under 0.4% of buildings carry colour or material tags, so the look comes from regional defaults by building type, with a deterministic hash of the OSM id for variety.
- Every engine keeps working: new glTF extensions are optional and every profile has a fallback.
- Licences: bundled assets CC0 only; data under CC BY or ODbL goes into the level credits; no raw OSM data in exports.
- The milestone rules of [plan.md](plan.md) apply: acceptance list, docs, benchmark, Godot and Blender screenshots, ADR, commit and push.

## M11 - Instancing and memory (speed) - done 2026-12-05 (ADR 0013)

- Trees, bushes and lamps as one mesh per kind with `EXT_mesh_gpu_instancing` (optional), merged meshes as fallback per profile (Unreal, `--no-instancing`).
- Godot plugin: a `GLTFDocumentExtension` that turns instanced nodes into `MultiMeshInstance3D` until Godot imports the extension natively.
- Explain and fix the 1.1 memory rise (538 -> 727 MB on the rural fixture).
- Done when: rural GLB at least 3x smaller, export not slower, peak memory at or below 1.0, the Godot plugin and Blender show the same trees as before, validator 0 errors.
- Result: rural GLB 191 -> 62 MB (3.1x), export 0.62 -> 0.35 s, peak memory 727 -> 293 MB instanced and 544 MB merged (1.0: 538 MB); Godot plugin builds MultiMeshes (CI), Blender imports the instances, validator 0 errors. Screenshots `docs/screenshots/m11-*`.

## M12 - Elevation from the best source - done 2026-12-05 (ADR 0014)

- Mapterhorn as the default elevation provider (Terrarium WebP tiles, anonymous), credits built per level from its `attribution.json`; GLO-30 and local GeoTIFF stay; AWS Terrarium as fallback.
- Copernicus range reads instead of whole 43 MB tiles; outlier removal.
- Canopy removal on 30 m data: lower the surface under forests (OSM woods and land cover) by the canopy height.
- Done when: the old-town and rural fixtures use 1 m SK data, a German and a Swiss bbox work, first run on a new area is not slower than 1.0, no forest humps on GLO-30 areas.
- Result: Mapterhorn is the default with per-area credits from its coverage index; old town at zoom 16 (0.8 m), Zurich and Munich work; first run on a new area downloads about 1-5 MB of tiles instead of a 43 MB Copernicus tile; canopy removal cuts the forest bias on GLO-30 from +12.4 m to +2.8 m. Range reads and outlier removal were dropped with reasons in ADR 0014. Screenshots `docs/screenshots/m12-*`.

## M13 - Land cover, ground and forests - done 2026-12-05 (ADR 0015)

- Trees where they really are: individual trees detected in the Meta / WRI Canopy Height Map v2 (about 1 m) with their measured height; tree species from `genus` and `leaf_type`; `natural=tree_row` as before.
- `tm-landcover`: ESA WorldCover 10 m (COG range reads) under everything OSM does not map.
- Ground: soft borders between natural classes, crisp edges for hard surfaces.
- No invented objects: generated street trees and lamps were tried and dropped (they are differences from reality).
- Done when: a poorly mapped rural bbox is not bare, forests have height variation, ground borders are soft, rural export within +10%.
- Result: 259,000 measured trees on the rural fixture (was 129,000 random), WorldCover fills unmapped ground, soft borders. Speed: +0.4-0.6 s on 13 km2 with live data, accepted in ADR 0015 for exact tree positions (`--canopy false` restores 1.0 speed); CI fixtures +4 %. Screenshots `docs/screenshots/m13-*`.

## M14 - Facades and roofs - done 2026-12-05 (ADR 0016)

- Ground floor shop fronts only where a shop or business is mapped in or on the building.
- Prefab panel facades for panel-era blocks of flats (`start_date`, levels, `building:material=panel`).
- Roofs from `roof:material`: standing-seam metal (copper green), slate, tiles.
- Done when: an old-town street view and a prefab estate are recognisable as such in Godot, export within +10%.
- Result: done; rural benchmark 1.28 s (M13 1.26 s). Deferred with reasons in ADR 0016: cornices, lit-window atlas, chimneys and dormers without tags, curtain walls. Screenshots `docs/screenshots/m14-*`.

## M15 - Streets and props - mostly done 2026-12-05 (ADR 0017)

- Done: barriers as geometry (walls, city walls, retaining walls, fences, guard rails, hedges); zebra crossings at marked `highway=crossing` nodes; traffic signals (at the kerb) and bollards as instanced models; all only where mapped.
- Open: lane lines, stop lines, turn arrows, raised kerbs; dual carriageway merge and review cases #29 and #43; tunnel portals; power lines; bus stops.
- Done when: the 50-junction review has no new errors and fixes the two open cases, crossings and fences are visible in the fixtures.
- Result: crossings, walls, fences and hedges visible in the old town; speed within 10 %. The two junction cases stay open. Screenshots `docs/screenshots/m15-*`.

## M16 - Water and coast - done 2026-12-05 (ADR 0018)

- `natural=coastline` to sea polygons (vector walk round the area, islands cut out); sea at sea level with the shore carved like lakes.
- Water material with a seamless wave normal map; `intermittent` streams as dry beds. Transparency and depth tint left out (ADR 0018).
- Done when: a coastal bbox (e.g. Split or Nice) has sea, lakes and rivers look like water in Godot and Blender.
- Result: Split has its sea, harbour and riva; rivers and lakes use the rippled material; benchmark unchanged. Screenshots `docs/screenshots/m16-*`.

## M17 - CC0 materials and compression - materials done 2026-12-05 (ADR 0019)

- Done: seven ambientCG CC0 materials (asphalt, lanes, setts, sidewalk, gravel, concrete, roof tiles, slate) at 1K, JPEG embedded as is, `--textures cc0|procedural`.
- Deferred with reasons in ADR 0019: KTX2 (JPEG instead), `--compress meshopt|draco`, LOD siblings, CC0 tree models.
- Done when: close-ups clearly better than M14, bundled set under 10 MB, generation not slower.
- Result: roofs and paving clearly better (side-by-side screenshot), set 5.8 MB, speed unchanged. Screenshots `docs/screenshots/m17-*`.

## M18 - Engine checks, quality debt, release 2.0 - done 2026-12-06

- Open the fixtures in Unity (glTFast) and Unreal 5 (both free), verify materials, instancing fallback, `UCX_` collision; Terrain3D import. Waiting for the owner: both need an account, Unreal about 100 GB.
- Done 2026-12-06: collision as convex parts instead of one box per mass (ear-cut triangles merged while convex, at most 24 parts, else one box; courtyards and L/U shapes are now right). Rural fixture 1.15 -> 0.81 s, old town 0.42 -> 0.33 s, because the minimum rotated rectangle was the slow part.
- Done 2026-12-06: golden snapshot test of the old-town manifest (chunks and triangles per category, 0.5 % tolerance across platforms), `crates/terramesh/tests/snapshot.rs`.
- Done 2026-12-06: property test for multipolygon ring assembly (500 random splits, reversals, shuffles and holes), `tm-osm/src/multipolygon.rs`.
- Done 2026-12-06: docs: architecture.md without the old gdext plugin, with the real providers, CC0 set and coast; README credits; engines.md collision.
- Unity and Unreal: not verified, owner decision 2026-12-06 (docs/engines.md says so).
- Release 2.0.0 published 2026-12-06 (owner approved): CI green on three OSes, install test 63-70 s from install to a level in Godot.
- Done when: all four engines are verified with screenshots, CI green on three platforms, release published (after the owner agrees).

## Order and size

M11 first (it frees size and memory for everything after it), then M12 and M13 (terrain and land), M14 and M15 (city), M16, M17, M18. Rough size: M11 S, M12 M, M13 M, M14 L, M15 L, M16 M, M17 M, M18 M.

## Optional, only on request

- Orthophoto ground tint for SK, NL, AT (CC BY 4.0), off by default.
- Overture building heights for buildings without `height` or `building:levels`.
- 3DMR landmark models, road signs, Unreal editor plugin, web version.
