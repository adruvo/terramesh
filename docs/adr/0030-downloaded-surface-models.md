# 0030 - Building heights from downloaded national surface models

Date: 2026-12-06. Status: accepted.

## Context

ADR 0021 measures each building from a lidar surface model (DSM), but only from a file the user
downloaded. Without it heights come from tags and style defaults, the largest measured error
(MAE 4.5 to 5 m). Plan 4 M28 asks for the same measurement automatically wherever an open
national surface model can be fetched per area.

## Decision

- `--heights surveyed` (default; off with `--dem`; a `--surface-model` file wins): the first
  registry source of kind `SurfaceModel` covering the area (ADR 0028) is read tile by tile
  through the cache, the windows are mosaicked (`tm_elevation::surface::mosaic`, NaN in gaps)
  and measured with the ADR 0021 code (90th percentile of surface minus ground per mass).
- First source: North Rhine-Westphalia DOM1 (1 m lidar, ETRS89 / UTM 32N, 1 km GeoTIFF tiles,
  dl-de/zero-2.0), tile names from the server's XML index (cached 30 days, newest year per
  tile). A 1.5 km area needs 6 tiles (17 MB, cached a year), measuring takes about 7 s.
- At most 400 tiles (km2) per run; larger areas keep tag and default heights.
- Further sources are entries in the registry plus a tile function: Czech DMP 1G (LAZ point
  clouds, needs a LAZ reader), Austria, Switzerland (swissSURFACE3D raster, LV95 is already
  supported), Netherlands (AHN, RD New is already supported), other German states.

## Validation

Independent reference: NRW LoD2 CityGML (roof top above ground per building, from the state's
building model, not from the DOM raster), Cologne old town 6.950,50.935,6.965,50.945,
`tools/fidelity/heights_citygml.py`, 2496 matched buildings:

| Heights from | n | Bias | Mean abs error | Within 2 m |
|---|---|---|---|---|
| OSM tags and defaults (`--heights osm`) | 2496 | -1.93 m | 4.83 m | 30.1 % |
| Downloaded DOM1 (`--heights surveyed`), all | 2496 | 0.09 m | 1.75 m | 79.0 % |
| of which measured | 2222 | 0.00 m | 1.51 m | 84.0 % |

The rest are buildings too small or missing in the DOM (157 defaults, 117 tagged).

## Consequences

The fixtures use `--dem`, so their output and the determinism hash are unchanged.
