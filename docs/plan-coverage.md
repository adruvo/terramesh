# Plan 4 - Real data everywhere (M27-M34)

Date: 2026-12-06. Follows [plan-fidelity.md](plan-fidelity.md) (M19-M26, release 3.0.0).

## Where we are

Version 3.0 builds a level from OSM and fills in surveyed data where an open source exists:
LoD2 buildings (NL, Bavaria, Switzerland), roof colours from orthophotos (7 sources), tree
registers (Vienna), field parcels (Austria), canopy heights and leaf type (global and EU). The
fidelity report ([fidelity.md](fidelity.md)) shows the gap: with OSM alone building heights are
off by 4.5 to 5.5 m on average and only 28 to 30 % are within 2 m; with a lidar surface model they
are within 2 m for 93 %. Farmland without parcels is one flat colour.

So the next phase is breadth: the same surveyed quality in more countries, chosen automatically
by area, and the measured gaps that remain (ground colour, water, hedgerows).

## Rules (unchanged)

- Only data whose licence allows a redistributed derived level (CC0, CC BY, DL-DE BY/Zero,
  Licence Ouverte, OGD); no imagery or raw OSM in exports; aggregated values only (per building,
  per field, per polygon).
- No paid services, no GPL code. Every new source has a credit line, a cache TTL and a test
  against a cached sample; areas without the source fall back to what 3.0 does.
- Every milestone measures before and after with `tools/fidelity` and records the numbers.
- Never invent objects: a source missing means the OSM result, not generated detail.

## M27 - Source registry and coverage report (done 2026-12-06)

- One registry of all surveyed sources (country or region box, kind, licence, credit, URL,
  cache TTL) replacing the per-module `for_area` lists; `terramesh sources --bbox ...` prints
  what will be used for an area and why (inside box, service reachable).
- `docs/coverage.md` generated from the registry: a table per country of what is surveyed
  (buildings, heights, roofs, trees, fields, colours), plus a map image.
- Parallel downloads across sources with one progress line; one retry policy.
- Done when: `terramesh sources` lists the right sources for Rotterdam, Munich, Zurich, Vienna,
  Bratislava and a rural Austrian area; coverage page generated in CI.

## M27b - Global sources (the whole world, not only Europe) (fields done 2026-12-06, ADR 0029)

Every place on Earth already generates from global data (OSM, Mapterhorn / Copernicus GLO-30,
ESA WorldCover, CHMv2 canopy). These global sets lift the defaults everywhere:

- Field boundaries: Fields of The World global predictions (CC BY, GeoParquet per country,
  10 m, 2024 and 2025) where no surveyed parcels exist; crop class per field from ESA
  WorldCereal 2021 (CC BY 4.0, maize and winter cereal maps at 10 m), else "arable".
- Building heights: Overture buildings `height` (ODbL like OSM; lidar heights in the US and
  others) matched to OSM footprints; Google Open Buildings 2.5D Temporal (CC BY 4.0 and ODbL,
  Africa, South and South-East Asia, Latin America) heights per footprint; GHSL GHS-BUILT-H
  (CC BY 4.0, 100 m) as the local average that replaces the fixed style default for buildings
  with no other height.
- Result: field boundaries done (Fields of The World, measured against INVEKOS); WorldCereal
  crops postponed (no range-readable copy); GHSL heights rejected (worse MAE, ADR 0029);
  Overture and Google heights still to be measured outside Europe.
- Done when: a field area outside Europe (US Midwest or Argentina) shows field borders; building
  height MAE without tags drops in two non-European reference cities (measured against open
  lidar or LoD2 there, e.g. New York or Brisbane).

## M28 - Building heights from national surface models (NRW, Czech Republic, Switzerland done 2026-12-06, Austria 2026-12-07, ADR 0030)

The largest measured error left (heights MAE 4.5 m without a surface model, 0.35 m with one).
Read open lidar surface models (DSM) and terrain models (DTM) automatically for the area and
measure each building (the M20 `--surface-model` code, now with downloaded tiles):

- Austria: BEV ALS DSM and DTM 1 m (CC BY 4.0), Vienna ALS (CC BY 4.0).
- Netherlands: AHN DSM and DTM 0.5 m (CC0), where 3DBAG does not already match.
- Switzerland: swissSURFACE3D Raster and swissALTI3D (open geodata).
- Germany: state DOM and DGM 1 m (NRW, Saxony, Thuringia, Brandenburg, Berlin, Hamburg,
  Bavaria; DL-DE licences, each checked).
- Slovakia: ÚGKK DMP and DMR 5.0 (CC BY 4.0) tiles.
- Czech Republic: ČÚZK DMP 1G and DMR 5G under ČÚZK's open-data terms (CC BY 4.0; owner
  decision 2026-12-06 to include Czechia).
- COG range reads where offered, tiled downloads otherwise; nDSM per building = surface median
  minus ground, as in ADR 0021.
- Done when: heights within 2 m for at least 80 % of buildings in Vienna and Bratislava without
  a local file (reference: independent LoD2 or lidar points, not the same raster).
- Result 2026-12-07: Cologne 80.6 % and Ostrava 79.4 % against independent LoD2. Vienna has no
  reachable independent reference (74 % against OSM tags). Bratislava is not possible without
  a local file: ÚGKK offers the surface model only as country or lot ZIPs holding one
  compressed TIFF each (ADR 0030); the Netherlands are covered by 3DBAG.

## M29 - LoD2 in more regions (NRW, BE, BB, SN, MV, BW, RP, NI done 2026-12-07)

- Germany: state LoD2 CityGML (NRW, Baden-Württemberg, Hessen, Saxony, Thuringia, Brandenburg,
  Berlin, Hamburg, Bremen; licence per state) with the Bavarian parser (same AdV profile).
- Vienna: city LoD2 roofs (CC BY 4.0).
- Czech Republic: check ČÚZK's 3D building model (LoD1/LoD2) and use it if it is open.
- Tile index per source, streamed parsing as in ADR 0024, derived cache.
- Done when: five more regions match more than 85 % of OSM buildings with a footprint shift
  under 0.5 m; roof type agreement measured against the LoD2 itself in a held-out tile.
- 2026-12-07: eight German states through one table of tile layouts (`STATES` in lod2.rs:
  tile size, EPSG 25832/25833, URL pattern, zipped or plain CityGML): NRW, Berlin,
  Brandenburg, Saxony, Mecklenburg-Vorpommern, Baden-Württemberg, Rhineland-Palatinate, Lower
  Saxony (plus Bavaria). A `BuildingPart` is now a surveyed building of its own (Saxony and
  Berlin split most blocks into parts; Cologne went from 75 % to 83 %).
- Result, share of OSM buildings in the area with LoD2 (target 85 %, met in two of nine):

| Area | State | OSM buildings | With LoD2 | Shift |
|---|---|---|---|---|
| Stuttgart (9.172,48.773,9.184,48.780) | Baden-Württemberg | 733 | 86.9 % | 6.7 cm |
| Mainz (8.265,49.995,8.277,50.002) | Rhineland-Palatinate | 1170 | 86.4 % | 8.5 cm |
| Potsdam (13.055,52.395,13.067,52.402) | Brandenburg | 702 | 83.3 % | 0.5 cm |
| Cologne old town (6.950,50.935,6.965,50.945) | NRW | 1410 | 83.0 % | 3.5 cm |
| Schwerin (11.410,53.625,11.422,53.632) | Mecklenburg-Vorpommern | 835 | 79.9 % | 7.2 cm |
| Dortmund centre (7.455,51.510,7.470,51.520) | NRW | 1138 | 75.6 % | 2.4 cm |
| Hanover (9.732,52.370,9.744,52.377) | Lower Saxony | 768 | 68.6 % | 10.8 cm |
| Berlin Mitte (13.400,52.515,13.412,52.522) | Berlin | 162 | 54.9 % | 2.7 cm |
| Dresden old town (13.735,51.048,13.747,51.055) | Saxony | 242 | 33.5 % | 0.7 cm |

  The shift is under 11 cm everywhere. Low shares are inner-city blocks that OSM and the LoD2
  split differently (the surveyed area must be 70-140 % of the OSM outline); those buildings
  keep OSM or lidar heights. Since 2026-12-07 they take the height of the LoD2 building that
  covers at least half their footprint (90th percentile of its roof over the footprint, OSM
  roof shape kept): buildings with surveyed or measured heights in Berlin Mitte 54.9 % ->
  79.0 %, Dresden old town 33.5 % -> 59.1 %. Cutting the LoD2 meshes at the OSM outlines, for
  the geometry too, is still open.
- Not done: Hessen, Hamburg, Bremen, Saxony-Anhalt, Saarland (only large per-district or
  per-state zips; Range reads into the zip would work for four of them), Schleswig-Holstein
  (tile list in a GeoJSON index), Thuringia (download server in maintenance on 2026-12-07),
  Vienna (no direct download), Czech Republic (no open national LoD2 yet, ČÚZK ZMVP project).

## M30 - Field parcels across Europe (16 registers done 2026-12-07, ADR 0031)

- fiboa / Fields of The World GeoParquet sets on Source Cooperative (Netherlands BRP CC0,
  France RPG Licence Ouverte, German states DL-DE, Denmark, Ireland, Latvia, Lithuania,
  Portugal, Finland; licence per set) read by HTTP range requests on the GeoParquet row
  groups (Apache Arrow and Parquet crates, Apache-2.0), with the crop code mapped to the
  crop groups of ADR 0026.
- Czech Republic: LPIS farmer's blocks (DPB) with their land use (arable, grassland, vineyard,
  orchard), no crops, ČÚZK / MZe open data.
- Seasons: `--season spring|summer|autumn` picks the crop colours (cereals green in spring,
  golden in summer, stubble in autumn).
- Done when: farmland areas in five more countries show their parcels; time per km² within
  20 % of the Austrian OGC API path.
- 2026-12-07: the Fields of The World harmonized field data (fiboa GeoParquet per register,
  HCAT crops) covers 16 registers under open licences: SK, CZ, NL, DK, SE, Wallonia, Bavaria,
  NRW, Brandenburg, Lower Saxony, Thünen (all Germany), LT, FI, IE, ES, Tuscany. Parcels shown
  in six countries so far (SK, CZ, NL, DK, SE, DE). Time: the first run per register reads its
  footer (8-13 s), later areas take well under a second; the per-km2 comparison with the
  Austrian path is still to measure. Seasons not done.

## M31 - Ground colour from orthophotos, per polygon (fields and areas done 2026-12-08, ADR 0032)

The M25 leftover, under the no-imagery rule: one median colour per field, meadow, park,
plaza, parking and sports pitch, from the 3.0 orthophoto sources at zoom 16 or 17 (about
2 m per pixel, a few dozen tiles per km²); gain correction between neighbouring tiles;
road surface colour per road segment.
- Done when: delta E of ground polygons against the orthophoto below 10 for 80 % of them in
  three reference areas (same method as roof colours, ADR 0022).
- 2026-12-08: fields and open-ground areas carry the median colour of the orthophoto inside
  them (Trnava, Kolín, Flevoland: 17-64 fields and 5-41 areas each; the old crop and class
  colours were a median delta E of 29-35 off). Gain correction and road colours still open.

## M32 - Water

- Sea depth from EMODnet Bathymetry where its licence allows (to be confirmed per DTM
  version; else GEBCO, public domain); lake depth only where an open survey exists.
- Depth tint and shore line on the water material, transparency per engine profile.
- River banks from `natural=water` + waterways, with the bed below the water line.
- Done when: a coastal area (Netherlands or Croatia) shows its measured depth; a lake and a
  river look right in Godot and Blender.

## M33 - Hedgerows and tree lines

- Copernicus Small Woody Features when an anonymous download route exists; otherwise linear
  features traced from the canopy height model (measured, ADR 0015) where they are long and
  narrow, marked as `measured` in the provenance.
- Vineyard and orchard rows only where the parcel source tags them (no invented rows).
- Done when: hedgerows in a rural reference area are found within 3 m for 80 % of a manual
  sample of 50.

## M34 - Docs, coverage numbers, release 4.0

- Fidelity report per country in the README, coverage page, install test, release 4.0 after
  the owner agrees.

## Order

M27 first (it makes every later source cheap to add and shows coverage), then M27b (the
whole world gains), M28 (largest measured error in Europe), M29, M30, M31, M32, M33, M34. Each milestone is shipped on its own; numbers
before and after go into `docs/fidelity.md`.

## Known issues found on the way

- Rivers at the level edge (Cologne, Rhine): the water surface is drawn as a slab past the
  terrain edge with a visible side; to fix in M32 (water).

- Fixed 2026-12-06: buildings in the buffer that reach past the last chunk (no terrain there)
  floated out of the level, e.g. a 400 m industrial hall in Ostrava (18.233,49.797,18.253,49.808).
  They are now cut at the chunk edge (`tm_geom::building::clip_to_chunks`); buildings fully
  outside are dropped from the map, so manifest counts no longer include them.

- Fixed 2026-12-07: swissBUILDINGS3D ground surfaces lie about 3 m below the terrain, so Swiss
  LoD2 buildings were 3 m too tall; they now stand on swissALTI3D terrain (ADR 0030).

## Open questions for the owner

- Czech data: decided 2026-12-06, included (ČÚZK open-data terms, CC BY 4.0).
- Unity and Unreal stay unverified (owner, 2026-12-06), so engine work is not in this plan.
