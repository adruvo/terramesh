# Research for the realism plan (2026-12-05)

Input for [plan-realism.md](plan-realism.md). Three research passes after 1.0: an audit of what 1.0 deferred, how other OSM-to-3D tools reach realistic results, and which data, assets and glTF extensions fit Terramesh. Numbers marked "estimate" are ours, everything else has a source.

## 1. What 1.0 deferred (audit of docs/adr and code)

The code has no TODO markers; the gaps are in the ADR "Deferred" sections and the plan's results. The ones that matter for realism or correctness:

| Area | Gap | Evidence |
|---|---|---|
| Terrain | 30 m GLO-30 only; Mapterhorn (1 m national LiDAR) and Terrarium never implemented | ADR 0003 Deferred, `tm-core/src/credits.rs` |
| Terrain | Forest canopy stays in the surface model (forests on humps) | ADR 0003 point 2 |
| Terrain | Whole 43 MB Copernicus tiles downloaded, no range reads; no outlier removal | ADR 0003 |
| Land cover | `tm-landcover` is a stub; WorldCover moved M2 -> M6 -> M8, never done | `crates/tm-landcover/src/lib.rs` |
| Roads | Tunnels not drawn, dual carriageways not merged, crossings and stop lines parsed but unused, junctions are convex hulls | ADR 0005 Deferred |
| Roads | `lanes:forward/backward`, `turn:lanes` ignored | `tm-mapdata/src/roads.rs` |
| Buildings | Four 256 px facade styles, no ground floor, no regional styles | ADR 0004, ADR 0012 |
| Roofs | `roof:material` parsed but unused; no chimneys or dormers; big blocks forced flat | ADR 0006 |
| Water | No coastline (no sea anywhere), flat matte water, `intermittent` ignored | ADR 0007 |
| Props | Walls, fences, hedges, city walls, traffic signals, bollards, fountains parsed but never meshed; power lines not parsed | `tm-mapdata/src/areas.rs`, `tm-geom/src/ground.rs` |
| Vegetation | No generated street trees or lamps; `genus`/`species` unused | `architecture.md`, `vegetation.rs` |
| Export | No instancing, no meshopt, no LODs; trees merged per chunk (129k trees = most of a 191 MB GLB) | ADR 0008 Deferred, ADR 0012 |
| Engines | Unity and Unreal never opened; `UCX_` attach unverified; Terrain3D import unverified | `docs/engines.md` |
| Collision | One box per building mass, wrong on L and U shapes | ADR 0008 point 2 |
| Memory | Ground stage not tiled; peak rose 538 -> 727 MB with the 1.1 trees | ADR 0009, ADR 0012 |
| Tests | No golden snapshot tests or property tests promised by architecture.md | `architecture.md` Testing |
| Docs | README says "release candidate", architecture.md still describes gdext `tm-godot` and unimplemented providers as current | README, architecture.md |

## 2. How others get realistic results

OSM tag frequencies worldwide (taginfo API, 2026-12-05): building 716M; building:levels 44.4M (6.2%); height 28.5M; roof:shape 9.9M (1.4%); roof:colour 2.8M (0.39%); building:material 2.6M (0.36%); building:colour 1.5M (0.21%); shop 7.3M; entrance 5.6M; highway=crossing 13.9M; crossing:markings 11.9M; street_lamp 6.9M; bench 3.5M; traffic_signals 2.0M; turn:lanes 1.2M; natural=tree 35.3M; leaf_type 11.9M; genus 1.8M. https://taginfo.openstreetmap.org/api/4/key/stats

Consequence: colour and material tags are rare, so the look must come from defaults by building type and region; shops and entrances are common enough to drive ground floors.

- **Streets GL** (MIT, readable): a builder per roof shape incl. oriented variants; roof:levels defaults by shape; facade by building:material with default colours; separate wall and window textures with diffuse, normal and mask maps plus glow maps for lit windows; four flat-roof variants; tree species models chosen by genus then leaf_type, instanced, textured cards; land-use SDF for soft ground blending. https://github.com/StrandedKitty/streets-gl
- **OSM2World** (LGPL: ideas only, no code): street furniture (benches, bollards, bus stops, lamps), three window modes (flat, inset texture, geometry), 3DMR landmark models. https://wiki.openstreetmap.org/wiki/OSM2World , https://osm2world.org/blog/2025/09/05/3dmr/
- **Blosm** (GPL: ideas only): tileable textures, a lit-window share setting. https://github.com/vvoovv/blosm/wiki/Premium-Version
- **Split grammars / CityEngine CGA**: facade into floors, floors into bays, bays into windows (Müller et al. 2006, Wonka et al. 2003). https://course.ccs.neu.edu/cs5150f13/readings/muller_buildings.pdf
- **MSFS / Blackshark.ai**: realism came from regional facade styles and individually placed windows and lights, not from per-building accuracy. https://techcrunch.com/2020/08/17/meet-the-startup-that-helped-microsoft-build-the-world-of-flight-simulator
- **Baselines** Cesium OSM Buildings and MapLibre fill-extrusion are flat prisms; Terramesh is already above them.

Ranked techniques (realism gain / generation cost): per-storey facade layout with ground floors (very high / low); regional style defaults and a facade atlas (very high / negligible); roof defaults, roof materials, chimneys, dormers (high / low); species trees, tree rows, instancing (high / lower than today); road markings and curbs (high at street level / low); instanced street furniture plus generated lamps (medium-high / very low); land-cover ground blending and slope rock (high in the countryside / medium); weathering masks (medium / none); lit windows at night (high at night / none); geometric inset windows near the camera only (medium / high size).

Godot settings for a template scene: 4 shadow cascades, AgX, SSAO, light glow, depth fog with aerial perspective, optional SDFGI on Forward+. https://docs.godotengine.org/en/stable/tutorials/3d/environment_and_post_processing.html

Triangle budget (estimate): rural 0.3-0.6M, dense urban 2-4M triangles per km2 at LOD0 with instanced vegetation and props counted once.

## 3. Data, assets, glTF extensions

- **EXT_mesh_gpu_instancing**: Blender and Unity glTFast import it; Godot not yet (draft PR #112866 for 4.9 builds MultiMeshInstance3D; 1440 draw calls to 1); Unreal no evidence. As an optional extension, loaders without support show one mesh, so a merged fallback is still needed per profile. Estimate: 129k trees as TRS is about 5 MB instead of most of 191 MB. https://github.com/godotengine/godot/pull/112866 , https://docs.unity3d.com/Packages/com.unity.cloud.gltfast@6.8/manual/features.html
- **MSFT_lod**: almost no engine support; write LODs as sibling nodes with engine naming instead.
- **meshopt** (crate `meshopt`, MIT OR Apache-2.0): 2-4x smaller vertex data; not in stock Godot or Unreal. **Draco**: Unreal 5.4+ and glTFast, not Godot. Both opt-in per profile only. https://github.com/zeux/meshoptimizer
- **KTX2 / Basis Universal** (Apache-2.0): Godot, glTFast and Blender import it; encode once at build time for a bundled set. https://github.com/BinomialLLC/basis_universal
- **Mapterhorn**: GLO-30 plus national LiDAR (SK DMR 5.0 1 m, AT 1 m, DE states 1 m, PL 1 m, CH 0.5 m, FR 0.5 m, DK 0.4 m, CZ 5 m, NL 5 m; CC BY 4.0, dl-de, OGD, Licence Ouverte, some CC0), Terrarium WebP tiles and PMTiles, anonymous. Per-source attribution in https://download.mapterhorn.com/attribution.json . https://mapterhorn.com/data-access/
- **AWS Terrarium**: anonymous S3, mixed older sources; fallback only. https://registry.opendata.aws/terrain-tiles/
- **FABDEM**: CC BY-NC-SA, not allowed. **EU-DEM**: discontinued.
- **ESA WorldCover 10 m**: CC BY 4.0, anonymous COG on S3. https://registry.opendata.aws/esa-worldcover-vito/
- **Meta/WRI Canopy Height v2 (~1 m)**: CC BY 4.0, anonymous S3; tree height and density for forests. https://registry.opendata.aws/dataforgood-fb-forestsv2/
- **Overture buildings**: ODbL GeoParquet, anonymous; heights partly filled from other sources. https://docs.overturemaps.org/guides/buildings
- **CC0 assets**: ambientCG (CC0, may be bundled, https://docs.ambientcg.com/license/), Poly Haven (CC0, manual download only, https://polyhaven.com/license), Kenney (CC0, stylised), Quaternius (per kit CC0 or QAL: bundle only CC0 kits). Recommendation: a curated set of 8-12 materials at 1K KTX2 plus 3-5 tree models, about 5-10 MB, procedural textures kept as fallback.
- **Orthophotos with open licences** (CC BY 4.0): Slovakia ZBGIS 25 cm, Netherlands PDOK (check each year), Austria basemap.at. Not allowed: Esri World Imagery, Bing, Google. Optional ground tint only, off by default.

Licence note: elevation, land cover and canopy data under CC BY are data sources with attribution in the level's credits, like Copernicus today; the CC0-only rule applies to bundled assets.
