# 0024 - Surveyed LoD2 buildings replace extruded footprints

Date: 2026-12-06. Status: accepted.

## Context

Generated roofs follow OSM `roof:shape` or the style default. Against 3DBAG in central
Rotterdam, OSM-only buildings have a height MAE of 5.45 m (bias -2.61 m, 27.7 % within 2 m) and
the flat or pitched roof type agrees for 71.6 % (tools/fidelity/lod2.py, docs/fidelity.md).
Several regions publish surveyed LoD2 models under licences that allow redistributed derived
data.

## Decision

- `crates/terramesh/src/lod2.rs`, three sources picked by area (the more specific first, the
  next one when a source has no buildings there):
  - **3DBAG** (NL, CC BY 4.0): the WFS layer `BAG3D:tiles` gives the CityJSON tiles of the area
    (the OGC API's paging skips buildings, so it is not used). LoD2.2 solids with semantics.
  - **Bavaria** LoD2 (CC BY 4.0): CityGML 2 km tiles in UTM 32 from `download1.bayernwolke.de`.
  - **swissBUILDINGS3D 3.0** (swisstopo open data): newest CityGML edition per map sheet from
    the STAC API, streamed out of the zip (a sheet is 260 MB zipped, 2.4 GB of XML).
- Projections: RD New (oblique stereographic, PROJ's 7-parameter datum shift) and LV95
  (swisstopo's approximate formulas) join `tm_elevation::surface::Crs`, both checked against
  PROJ; projected coordinates go to local metres by an affine fit over the area. The median
  offset between matched footprints corrects the rest (measured: 1 mm NL, 8 cm BY, 12 cm CH).
- Heights are kept relative to each building's own ground (lowest GroundSurface z, or 3DBAG's
  `b3_h_maaiveld`) and stood on our terrain, so the vertical datum does not matter.
- Matching: every surveyed building belongs to the OSM building that contains its footprint
  centroid; when the surveyed footprints cover 70-140 % of the OSM outline, the OSM building
  becomes one mass whose walls and roof are the surveyed triangles (`Mass.lod2`). Its
  `wall_top`/roof height are set from the roof (p10, max) for collision and reports; OSM
  colours, materials and orthophoto roof colours stay.
- Walls get facade UVs (bays along the wall, storeys up), roofs the planar tile UVs.
- Parsed buildings are cached per source and area (`derived/lod2`): Zurich 9 s first, 51 ms
  after.
- `--buildings surveyed|osm` (default surveyed; off with `--dem`).

## Not done

- Other German states (NRW, Hamburg, Berlin, Saxony: same CityGML reader, different tile
  schemes), Austria and Czechia have no open LoD2 yet.
- Surveyed buildings missing from OSM are not added (OSM stays the list of buildings).
- Chimneys and dormers come only with the LoD2 geometry; tag-based details for non-LoD2 areas
  move to M24.

## Consequences

- Large first downloads in Switzerland and Bavaria (one sheet or 2 km tile per area, cached
  for 180 days).
- Building meshes in covered areas have more triangles (Rotterdam about 1 km²: 493 LoD2
  buildings).

Addendum 2026-12-07 (M29): North Rhine-Westphalia added. Its LoD2 uses the same AdV CityGML
profile as Bavaria, so both go through one tile reader (`adv_tiles`: tile size in km and a URL
pattern; a missing tile is empty). NRW tiles are 1 km, `LoD2_32_<e>_<n>_1_NW.gml`, dl-de/zero-2.0.
Measured footprint shift 1-3 cm; 75 % of OSM buildings in Cologne old town and 69 % in
Dortmund centre get LoD2 (plan-coverage.md M29). Swiss buildings now stand on swissALTI3D
terrain instead of their GroundSurface, which lies about 3 m below it (ADR 0030).

Addendum 2026-12-07 (M29, second part): the AdV reader is driven by a table of states (tile
size, EPSG 25832 or 25833, odd eastings for Baden-Württemberg, URL pattern, zipped or plain);
Berlin, Brandenburg, Saxony, Mecklenburg-Vorpommern, Baden-Württemberg, Rhineland-Palatinate
and Lower Saxony were added, licences checked in the GovData catalogue. A tile a server answers
with something other than a zip is skipped with a warning. Each CityGML `BuildingPart` is
now a surveyed building of its own; before, a block of parts became one building that no
single OSM outline matched. Match shares per city are in plan-coverage.md M29.

Addendum 2026-12-07 (height transfer): an OSM mass whose building got no LoD2 geometry and has
no measured height takes the height of the surveyed building covering most of its footprint,
if that covers at least half: the 90th percentile of the surveyed roof points over the
footprint is the total height, the OSM roof shape is kept (as in ADR 0021). Masses with a base
above ground (building parts on top of others) are left alone. Berlin Mitte: masses with
surveyed or measured heights 54.9 % -> 79.0 %; Dresden old town 33.5 % -> 59.1 %.

