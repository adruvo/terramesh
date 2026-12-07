# ADR 0031: Field parcels across Europe from the harmonized field registers

Status: accepted, 2026-12-07 (plan-coverage.md M30)

## Context

Surveyed field parcels with crops came only from Austria's INVEKOS OGC API (ADR 0026);
elsewhere the Fields of The World predictions give boundaries without crops (ADR 0029). The
Fields of The World team publishes the national and state farm registers in one schema
(fiboa) at `https://data.source.coop/ftw/harmonized-field-data/`: 79 collections, one
GeoParquet per register and edition (`<collection>/latest/<collection>.parquet`), each in its
source CRS, with the crop as a HCAT name (`hcat:name`), a bbox column and a STAC
`collection.json` giving the file size, the EPSG code and the licence.

## Decision

- Read the newest edition of a collection with the same range-request GeoParquet reader as
  the FTW predictions, moved to `geoparquet.rs`: footer, then only the row groups whose bbox
  statistics meet the area, in the file's CRS (the area's corners are projected into it).
- The registry lists the collections as `hfd-<collection>` (kind Fields, after INVEKOS,
  before FTW); the first that returns parcels wins. Only collections whose licence allows a
  redistributed derived level and whose CRS is supported are listed: Slovakia, Czech
  Republic, Netherlands, Denmark, Sweden (CC0); Wallonia, Bavaria, Lithuania, Finland,
  Ireland, Spain, Tuscany, Thünen crop map of Germany (CC BY 4.0); NRW, Brandenburg, Lower
  Saxony (dl-de/by-2.0).
- Left out: CC BY-SA (Latvia, Estonia, Slovenia and Lithuania's EuroCrops copy), NC, GPL and
  "other" licences (France, Poland, Portugal, Croatia, Flanders, Andalusia, Catalonia and
  others) until each licence is checked; collections without crops where a register with crops
  covers the area; Austria, which INVEKOS already covers. France would also need Lambert-93.
- Projections added: SWEREF99 TM (3006) and ETRS-TM35FIN (3067), both UTM on GRS80.
- Crops: `Crop::from_hcat` maps HCAT names by keywords to the crop groups of ADR 0026.
- Parcels are cached per collection, file size (a new edition changes it) and area.

## Results

First runs read the footer once per collection (8-13 s); a 4 km2 area then reads 1-4 row
groups. Parcels over farmland: Trnava (SK) 30, Kolín (CZ) 31, Flevoland (NL) 109, Denmark
29, Skåne (SE) 65, Bavaria 105. In Trnava the parcels line up with the field tracks and tree
lines of OSM (docs/screenshots/m30-trnava-godot.png).
