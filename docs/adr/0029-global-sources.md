# 0029 - Global field boundaries; no global building-height raster

Date: 2026-12-06. Status: accepted.

## Context

Every place on Earth generates from global data (OSM, terrain, WorldCover, CHMv2), but farmland
outside Austria was one flat colour per landuse polygon and building heights without tags use
the style default. Plan 4 M27b looked for global open sources that improve both.

## Field boundaries: Fields of The World, 2nd edition (adopted)

- Global field boundary predictions from Sentinel-2 (10 m), years 2017-2025, CC BY 4.0 (the
  collection's own `license` field), GeoParquet per UTM zone (about 4 GB each) on Source
  Cooperative, sorted in space with a bounding box per row group (8192 fields).
- Read: the footer (about 2 MB, cached) and only the row groups over the area, fetched as one
  range per row group (the projected columns are adjacent); the `parquet` crate (Apache-2.0,
  zstd only, no Arrow) on a cache-backed reader. A 3 x 3 km area reads 2 to 3 row groups,
  18 MB on first run, nothing afterwards. Streaming reads outside prefetched chunks are refused
  (a first version let the library stream to the end of the file, 2.3 GB per row group).
- Used where no surveyed register covers the area (`--fields surveyed`, the default; INVEKOS
  first). Predictions carry no crop: the cell keeps its ground class (landuse or WorldCover)
  and each field gets the same small brightness and hue spread as surveyed parcels, so its
  border shows. Fields only mark farmland and meadow cells; forest, water, paving stay.
- Measured against INVEKOS (16.48,47.99,16.52,48.02, `tools/fidelity/fields.py`, 2 m raster):

  | Score filter | Predicted | Area recall | Area precision | Fields >= 0.5 ha with IoU >= 0.5 | Merged |
  |---|---|---|---|---|---|
  | none (adopted) | 284 | 66.4 % | 98.8 % | 34.5 % | 33.1 % |
  | score >= 20 | 175 | 51.3 % | 98.9 % | 29.8 % | 16.7 % |
  | score >= 40 | 77 | 31.3 % | 98.9 % | 13.1 % | 10.3 % |

  Predicted fields almost never lie off real fields; a third of the parcels get their real
  border, narrow Austrian strips are often merged. OSM alone gives none.

## Crop types: ESA WorldCereal 2021 (not now)

CC BY 4.0 (Zenodo record 7875105), but published as deflate-compressed zip archives of 4 to 25 GB
per product, so no range reads into the GeoTIFFs inside. Revisit if a cloud-optimised copy
appears; crops stay surveyed-only (ADR 0026).

## Building heights: GHSL GHS-BUILT-H (rejected)

Global average net building height per 100 m cell (2018, CC BY 4.0, one BigTIFF COG). Tried on
the old-town reference (lidar, 575 buildings with default height):

| Default heights from | Mean abs error | Within 2 m |
|---|---|---|
| Style default (current) | 5.46 m | 22.4 % |
| GHSL cell mean | 6.42 to 6.51 m | 18.1 to 18.8 % |
| GHSL only to raise buildings over 150 m2 | 5.31 m | 22.1 % |

A cell average is not a building height (a shed beside a block gets the block's height), and
the best variant moves the error by 0.15 m with fewer buildings within 2 m. Not used. Overture
and Google Open Buildings heights are left for a measured test outside Europe (their European
heights come from OSM).

## Consequences

`ftw` is a global entry in the source registry (ADR 0028) and appears in `docs/coverage.md`.
Levels with `--dem` (the fixtures) are unchanged, so the determinism hash stays.
