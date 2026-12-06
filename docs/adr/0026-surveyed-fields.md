# 0026 - Surveyed field parcels and crops; coastline gaps

Date: 2026-12-06. Status: accepted.

## Context

Farmland came from OSM `landuse=farmland` polygons, which in Central Europe cover whole
plains with one outline: the level showed one brown surface where the real landscape is a
patchwork of narrow fields with different crops (`docs/screenshots/m25-fields-osm-vs-invekos.jpg`,
left). Plan M25 asked for real field borders and crops from open parcel data.

## Decision

- **Source**: Austria's INVEKOS Schläge (Agrarmarkt Austria, CC BY 4.0 AT, free use
  including derived products with attribution) through the AMA OGC API Features service
  (`gis.lfrz.gv.at`). The newest `invekos_schlaege_*_polygon` collection is used; pages of 100
  by `startIndex`, raw pages cached 90 days, the parsed area in the derived cache. Areas outside
  Austria make no request. Czech LPIS (DPB) only gives farmer's blocks without crops and its
  WFS licence is not stated, so it is not used; other countries follow when a source with a
  clear licence and crops exists (fiboa sets are candidates).
- **Crop groups** from the German crop names: grassland, fallow, cereal, maize, oilseed, legume,
  root, vegetable, vineyard, orchard, other. Each has an early-summer colour from above; every
  field gets a +-7 % brightness and hue spread from its id, so neighbouring fields of one crop
  still show their border.
- **Ground**: fields replace landuse and satellite land cover (priority 2) but not forest,
  water, paving, roads or buildings. Grass crops become meadow ground, the rest farmland; field
  borders stay crisp (no blending between fields of the same class).
- Only aggregated per-field data goes into the level: polygon and crop group, no imagery.
- `--fields surveyed|osm` (default surveyed, off with `--dem`); the credit is added when fields
  were loaded.

## Coastline gaps

A coastline piece that ends inside the area (a broken or missing way) was pulled to the nearest
edge of the area, which could flood land. Now the closest interior end and start within 1 km are
joined first (land stays on the left); a piece that reaches its own start is a closed ring.
Tests: `gap_inside_the_area_is_bridged`, `broken_island_ring_closes`.

## Measured, not changed

Lifting the 8000 m² limit for hipped roofs on courtyard blocks changes 1 of 103 235 buildings
in central Vienna and none in the Bratislava fixture or central Rotterdam (3DBAG roof type
agreement 71.6 % either way), so the rule stays.

## Deferred

Ground tint from orthophotos per field (needs a lower-zoom orthophoto source or hundreds of
zoom 19 tiles per km²), water depth tint and shore line (no open bathymetry for inland water),
Small Woody Features (no anonymous download route confirmed).
