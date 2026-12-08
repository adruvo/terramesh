# ADR 0032: Ground colour from orthophotos, per polygon

Status: accepted, 2026-12-08 (plan-coverage.md M31)

## Context

Ground colours came from the ground class or the crop (ADR 0026), so a field of bare soil in
spring looked like ripe grain and every lawn had one green. The no-imagery rule (ADR 0022)
forbids putting photo pixels into the level, but one measured colour per polygon is a fact
about the polygon, like the roof colour per building.

## Decision

- With `--colours ortho` and an open orthophoto source for the area (the same sources as the
  roof colours), fetch the tiles over the whole area and measure per field (`MapData::fields`)
  and per open-ground area (grass, park, pitch, meadow, farmland, orchard, vineyard, scrub,
  heath, sand, parking, plaza) the median per channel of the pixels inside the polygon shrunk
  by 2 m (field edges, trees and shadows along borders). Built-up land, forest and water are
  not measured: the photo shows roofs, canopy or reflections there, not ground.
- Polygons whose centre lies outside the area, or with fewer than 24 samples, keep their crop
  or class colour.
- The ground grid keeps the area index per cell and uses the area's colour only where that
  area's class survived later layers (fields, buildings, roads, rails, water).
- The colour is not cached with the fields or areas (`#[serde(skip)]`), so cached parcels from
  before stay valid.

## Results

| Area | Source | Fields | Areas | Median delta E of the old colours against the photo |
|---|---|---|---|---|
| Trnava (SK) | sk-zbgis | 17 | 5 | 30.8 |
| Kolín (CZ) | cz-cuzk | 20 | 38 | 29.1 |
| Flevoland (NL) | nl-pdok | 64 | 41 | 34.9 |

The level now carries the measured median itself, so the remaining difference is the texture
jitter (a few percent of brightness). The cost is the tiles over the whole area at zoom 18
(320-360 tiles for 4 km2, 3-11 s on a first run).

Not done yet: gain correction between neighbouring tiles and the road surface colour per
segment (M31 rest); the photos are of one season, which M30 seasons will have to respect.
