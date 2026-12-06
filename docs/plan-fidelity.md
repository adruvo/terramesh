# Plan 3: fidelity to the real place (M19-M26)

Owner, 2026-12-06: "chceme aby to co najviac zodpovedalo realite": as close to reality as possible, and finish what earlier plans left open. Sources and reasons: [research-fidelity.md](research-fidelity.md).

## Principles

- Measured beats mapped beats modelled beats default. Every value records where it came from (tag, measurement, model, default), and the fidelity report counts them.
- Nothing invented where data exists; where no data exists, the default must be plausible and is reported as a default.
- Speed: a milestone may not slow the CI fixtures by more than 10 % without an ADR; new data is read per area (range reads, tiles, bbox APIs) and cached. Live-data runs may cost more when the gain is measured.
- Licences: only open data that allows a redistributed derived level; every source used goes into CREDITS.txt; dl-de/by and CC BY data stay attributed per layer; no imagery is stored in exports, only derived values.
- Milestone rules of [plan.md](plan.md) apply (done-when list, docs, benchmark, Godot and Blender screenshots, ADR, commit and push).

## M19 - Fidelity report (measure first) - done 2026-12-06 (ADR 0020)

- Done 2026-12-06: provenance per building mass (`height_source`) and tree (`source`), counts in `manifest.json`. Old town: building heights 1728 tagged, 1011 default (37 %); trees 1243 mapped, 369 modelled, 29 tagged. Rural (live canopy): 1575 of 1582 building heights default (99.6 %); 247,450 trees measured.
- Done 2026-12-06: building heights vs lidar (SK DMP 2.0), `tools/fidelity/heights.py`, baseline in [fidelity.md](fidelity.md): mean abs error 5.25 m, tagged buildings too low by 3.7 m. Provenance counts in the CI snapshot.
- Done 2026-12-06: trees vs the Vienna register (`tools/fidelity/trees.py`, `--debug` writes `debug/trees.json`): 83.9 % found within 3 m, height inside class 36.8 %; fixed the tagged tree height scale.
- Done 2026-12-06: roof colour vs basemap.at orthophoto (`tools/fidelity/roofs.py`): delta E median 27.9, pitched roofs too red and dark. Rural lidar check not possible yet (LOT28 surface model unpublished): rural baseline is the provenance count. Screenshots `docs/screenshots/m19-*`.

- `tools/fidelity`: per fixture and test city, compare the level with independent references: building height vs national nDSM (SK, CZ), roof colour vs orthophoto, tree positions and heights vs a city register (Vienna), ground class vs orthophoto. Output: error metrics plus the share of values by provenance (tag, measured, model, default).
- Provenance fields in the manifest (per building and tree, counts per chunk).
- Done when: baseline numbers for old town, rural and one Vienna area are in docs/fidelity.md and CI keeps the provenance counts.

## M20 - Real building heights - done 2026-12-06 (ADR 0021)

- Overture buildings: checked, not built: in Slovakia it carries almost no heights (2 of 1780 rural, 144 of 1555 old town), all from OSM and ML.
- `--surface-model <GeoTIFF>`: measured height per building mass from a national lidar DSM the user downloads once (Slovakia publishes it only per lot). UTM, ETRS89-TM, S-JTSK Krovak, lon/lat; window read in parallel; +0.4 s on 2 km2.
- Defaults recalibrated on lidar: 3.2 m per storey, 1.5 m ground extra.
- EUBUCCO: not built (Slovak rows come from OSM and ML).
- Result: old-town mean abs error 5.25 -> 0.35 m with the lidar file, 4.55 m without; defaults 11 of 1842 masses with the file. CI fixtures unchanged. Roof slope and ridge fitting moved to M21. Screenshots `docs/screenshots/m20-*`.

## M21 - Real roofs (LoD2) - done 2026-12-06 (ADR 0024)

- One CityGML/CityJSON LoD2 reader: 3DBAG (NL, bbox API), German states (national LoD2 profile, per-tile cache), swissBUILDINGS3D; the real roof replaces the guessed one, matched to the OSM footprint; layers keep their own credit.
- Chimneys and dormers only from LoD2 or tags; lift the flat rule for large courtyard blocks where the skeleton works; glass curtain walls from `building:material=glass`; cornices on tagged historic buildings.
- Done 2026-12-06: 3DBAG (WFS tile index + CityJSON tiles), Bavarian CityGML 2 km tiles and swissBUILDINGS3D (STAC, streamed zip) replace matched OSM buildings with surveyed walls and roofs; RD New and LV95 projections; per-area parse cache. Rotterdam OSM-only baseline vs 3DBAG: height MAE 5.45 m, roof type agreement 71.6 %. Moved to M24: tag-based chimneys, dormers, glass curtain walls, cornices and the courtyard flat rule; other German states are follow-ups.
- Done when: a Munich, a Rotterdam and a Zurich area show real roofs in Godot and Blender, roof-shape agreement with LoD2 measured in the fidelity report.

## M22 - Real colours from orthophotos - done 2026-12-06 (ADR 0022)

- Source registry with SK (ZBGIS WMS as EPSG:3857 tiles, no S-JTSK maths needed), CZ, AT, CH, NL, FR, ES; zoom 18 tiles only under buildings, cached.
- Roof colour per mass (bright-half median in the footprint shrunk by 1.5 m); photo wins over tags; `--colours ortho|defaults`; only colours are exported.
- Roof material factor compensates the grey texture mean.
- Result: delta E median Vienna 27.2 -> 1.2, Brno 33.1 -> 1.0, Bratislava 37.2 -> 1.4; cached runs +40-70 ms, first run 2-6 s of downloads per km2.
- Moved to M25: ground tint per texel, pitches, parking and road surface, WorldCover Sentinel-2 fallback, tile gain correction. Open: German state sources (Bayern, NRW URLs to fix). Screenshots `docs/screenshots/m22-*`.

## M23 - Trees as they are - done 2026-12-06 (ADR 0023)

- Crown width per tree by region growing on the canopy model; crown height and shape from it.
- Leaf type and genus everywhere: ForestPaths genus map (anonymous, CC BY 4.0) and, if the owner creates a free Copernicus Data Space account, HRL Dominant Leaf Type 2024.
- City tree registers (Vienna, Berlin, Paris, Barcelona, NYC; Bratislava after its licence is checked): exact position, species, height and crown; they replace detected trees nearby.
- Tree models per genus (spruce, pine, larch, beech, oak, lime, birch, poplar) instead of three silhouettes.
- Done 2026-12-06: crown width per tree by seeded region growing on the canopy model (+50 ms); mapped trees take the crown width, and the height when untagged, of the detected crown they stand in. Vienna: crown bias +1.02 -> -0.01 m, crown MAE 3.62 -> 3.56 m (register classes are 3 m wide); tagged heights stay first (letting the canopy model win was worse: height MAE 4.15 -> 4.6 m).
- Done 2026-12-06 (2): HRL Dominant Leaf Type through CDSE S3 (SigV4 headers, LZW COGs, LAEA), Vienna tree register adapter (genus, classes, replaces OSM trees within 3 m). ForestPaths genus map left out (zip archives only), more registers and per-genus models are follow-ups.
- Done when: tree position and height error vs the Vienna register measured and improved against M19; crown widths vary with the data.

## M24 - Streets as mapped (M15 leftovers) - done 2026-12-06

- Lane lines from `lanes`, `lanes:forward/backward`, stop lines at signals, turn arrows from `turn:lanes`, raised kerbs from `kerb`/`sidewalk`.
- Dual carriageway merge, junction review cases #29 and #43, tunnel portals.
- Power lines and towers, bus stops and shelters, street lamps already; all only where mapped.
- Done 2026-12-06 (1): junction clusters merge dual carriageway halves, hulls follow the slope, terrain conformed under them, joining paths stop at the hull (ADR 0025). Review: #29 and #43 fixed, 3 of 50 wrong (#2, #16 tracks at platforms; #25).
- Done 2026-12-06 (2): lane lines, centre lines, turn arrows, stop lines, kerb heights from tags, tunnel portals, power towers, poles and wires, bus stops and shelters, glass curtain walls, mapped chimneys (ADR 0025). Screenshots `docs/screenshots/m24-*`. Dormers, roof chimneys and cornices are not tagged in practice and stay out (no invented detail); the courtyard flat-roof rule moves to M25.
- Done when: the 50-junction review passes with the two open cases fixed; markings visible in the fixtures.

## M25 - Land and water (M13 and M16 leftovers) - done 2026-12-06

- From M24: the courtyard flat-roof rule (buildings with inner courtyards and no `roof:shape`).
- fiboa field parcels with crop type (CC0/CC BY sets only) for real field borders and crop textures.
- Small Woody Features (hedgerows) when an anonymous route is confirmed.
- Coastline robustness for gaps inside the area; water depth tint, optional transparency per profile, shore line.
- From M22: ground tint per texel from orthophotos (WorldCover Sentinel-2 composite as global fallback), pitches, parking, road surface colour, gain correction between tiles.
- Done 2026-12-06: Austrian INVEKOS parcels with crop colours (`--fields`), coastline gaps inside the area bridged, courtyard roof rule measured and kept (ADR 0026). Deferred with reasons in the ADR: orthophoto ground tint, water depth and shore line, Small Woody Features.
- Done when: a CZ or AT farmland area shows its real field pattern; a broken-coastline test passes.

## M26 - Export and release 3.0

- meshopt (opt-in per profile) and LOD siblings for large levels; KTX2 only if an engine needs it.
- Docs, fidelity report in the README, release 3.0 after the owner agrees.
- 2026-12-06: meshopt and LOD extensions decided against (ADR 0027: Godot and Blender cannot read them); fidelity table in the README. Waiting for the owner to agree to release 3.0.
- Done when: release published with the fidelity numbers.

## Order and owner decisions

Order: M19 first (numbers), then M20 and M22 (largest visible gain per cost), M23, M21, M24, M25, M26.
Owner decisions needed: a free Copernicus Data Space account for HRL leaf type (M23; ForestPaths works without it); Unity and Unreal stay unverified (owner, 2026-12-06).
