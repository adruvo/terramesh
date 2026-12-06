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

## M27 - Source registry and coverage report

- One registry of all surveyed sources (country or region box, kind, licence, credit, URL,
  cache TTL) replacing the per-module `for_area` lists; `terramesh sources --bbox ...` prints
  what will be used for an area and why (inside box, service reachable).
- `docs/coverage.md` generated from the registry: a table per country of what is surveyed
  (buildings, heights, roofs, trees, fields, colours), plus a map image.
- Parallel downloads across sources with one progress line; one retry policy.
- Done when: `terramesh sources` lists the right sources for Rotterdam, Munich, Zurich, Vienna,
  Bratislava and a rural Austrian area; coverage page generated in CI.

## M28 - Building heights from national surface models

The largest measured error left (heights MAE 4.5 m without a surface model, 0.35 m with one).
Read open lidar surface models (DSM) and terrain models (DTM) automatically for the area and
measure each building (the M20 `--surface-model` code, now with downloaded tiles):

- Austria: BEV ALS DSM and DTM 1 m (CC BY 4.0), Vienna ALS (CC BY 4.0).
- Netherlands: AHN DSM and DTM 0.5 m (CC0), where 3DBAG does not already match.
- Switzerland: swissSURFACE3D Raster and swissALTI3D (open geodata).
- Germany: state DOM and DGM 1 m (NRW, Saxony, Thuringia, Brandenburg, Berlin, Hamburg,
  Bavaria; DL-DE licences, each checked).
- Slovakia: ÚGKK DMP and DMR 5.0 (CC BY 4.0) tiles; Czech Republic only if the ČÚZK DMP licence
  is confirmed as CC BY 4.0 (the open-data policy says so, the DMP record does not).
- COG range reads where offered, tiled downloads otherwise; nDSM per building = surface median
  minus ground, as in ADR 0021.
- Done when: heights within 2 m for at least 80 % of buildings in Vienna and Bratislava without
  a local file (reference: independent LoD2 or lidar points, not the same raster).

## M29 - LoD2 in more regions

- Germany: state LoD2 CityGML (NRW, Baden-Württemberg, Hessen, Saxony, Thuringia, Brandenburg,
  Berlin, Hamburg, Bremen; licence per state) with the Bavarian parser (same AdV profile).
- Vienna: city LoD2 roofs (CC BY 4.0).
- Tile index per source, streamed parsing as in ADR 0024, derived cache.
- Done when: five more regions match more than 85 % of OSM buildings with a footprint shift
  under 0.5 m; roof type agreement measured against the LoD2 itself in a held-out tile.

## M30 - Field parcels across Europe

- fiboa / Fields of The World GeoParquet sets on Source Cooperative (Netherlands BRP CC0,
  France RPG Licence Ouverte, German states DL-DE, Denmark, Ireland, Latvia, Lithuania,
  Portugal, Finland; licence per set) read by HTTP range requests on the GeoParquet row
  groups (Apache Arrow and Parquet crates, Apache-2.0), with the crop code mapped to the
  crop groups of ADR 0026.
- Seasons: `--season spring|summer|autumn` picks the crop colours (cereals green in spring,
  golden in summer, stubble in autumn).
- Done when: farmland areas in five more countries show their parcels; time per km² within
  20 % of the Austrian OGC API path.

## M31 - Ground colour from orthophotos, per polygon

The M25 leftover, under the no-imagery rule: one median colour per field, meadow, park,
plaza, parking and sports pitch, from the 3.0 orthophoto sources at zoom 16 or 17 (about
2 m per pixel, a few dozen tiles per km²); gain correction between neighbouring tiles;
road surface colour per road segment.
- Done when: delta E of ground polygons against the orthophoto below 10 for 80 % of them in
  three reference areas (same method as roof colours, ADR 0022).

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

M27 first (it makes every later source cheap to add and shows coverage), then M28 (largest
measured error), M29, M30, M31, M32, M33, M34. Each milestone is shipped on its own; numbers
before and after go into `docs/fidelity.md`.

## Open questions for the owner

- Czech data: wait for a clear ČÚZK licence for DMP, or use only what is certain (fields are
  not available with crops; LPIS blocks without crops add little).
- Unity and Unreal stay unverified (owner, 2026-12-06), so engine work is not in this plan.
