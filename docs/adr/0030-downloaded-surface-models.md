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
- Second source: Czech DMP 1G (ČÚZK ATOM, "no conditions apply"), LAZ point clouds per SM5
  sheet (2.5 x 2 km, about 3 MB, roughly one point per 5 m2) in S-JTSK. The sheet list with a
  lon/lat polygon per sheet comes from the ATOM feed (24 MB, cached 90 days). Points are
  rasterised to 1 m (highest point per cell), empty cells up to 3 m from a point filled with
  the mean of their neighbours. Read with the `las` crate (MIT) and its `laz` backend
  (Apache-2.0).
- Third source: Switzerland swissSURFACE3D Raster (0.5 m lidar COG per km2 in LV95, about
  13 MB, swisstopo open geodata), tiles found through the STAC API by bbox, newest year per
  tile. In Switzerland swissBUILDINGS3D replaces matched buildings afterwards (ADR 0024), so the
  surface model fills in the buildings LoD2 does not match.
- Fourth source: Austria BEV ALS DSM (1 m, CC BY 4.0). BEV publishes one Cloud-optimised
  BigTIFF per 50 km tile in EPSG:3035 (6-9 GB each), so only the internal tiles over the area
  are read with HTTP range requests (one request per row of internal tiles, plus the matching
  slices of the offset and byte-count arrays). The 2025 mosaic uses 512 px tiles, LZW and the
  floating-point predictor (TIFF predictor 3), both handled; the newest yearly mosaic
  (`<year>0915/`) is found by probing a Vienna tile, a 404 is cached for 30 days. ETRS89-LAEA
  (EPSG:3035) was added to the projections (matches PROJ to 1 cm). A 1 km2 area in Vienna
  downloads about 10 MB.
- At most 400 tiles (km2) per run; larger areas keep tag and default heights.
- Footprints up to 60 m2 (garages, sheds) are shrunk by 0.5 m instead of 1 m and need 4
  samples instead of 12; before, 96 % of the unmeasured buildings were under 60 m2.
- Further sources are entries in the registry plus a tile function: other German states.
- Not added, checked 2026-12-07:
  - Slovakia: ÚGKK publishes DMP 1.0 (1 m, CC BY 4.0) only as one 155 GB ZIP holding a single
    deflate-compressed 122 GB TIFF, and DMP 2.0 as one ZIP per lot, again a single
    Deflate64-compressed TIFF, so no part can be read without downloading everything. The
    INSPIRE WCS (`el__EL.GridCoverage`, EPSG:3046) serves the terrain model only (its maximum
    next to the 125 m Nivy Tower is 183 m ellipsoidal), and the MAPKA export is interactive.
    Slovak areas therefore keep OSM heights; a DMP section exported from MAPKA can be passed
    with `--surface-model` (S-JTSK and ETRS89-TM34 are both supported).
  - Netherlands: every building already gets surveyed heights from 3DBAG (ADR 0024), which is
    itself derived from AHN, so an AHN reader would add nothing measurable.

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

With the small-footprint rule: all 80.6 % within 2 m (MAE 1.76 m), 2456 measured.

Czech Republic, Ostrava (18.233,49.797,18.253,49.808) against the city's own 3D building model
LOD 2.3 (photogrammetric, S-JTSK multipatch, `tools/fidelity/heights_shp.py`), 2384 buildings:

| Heights from | Bias | Mean abs error | Within 2 m |
|---|---|---|---|
| OSM tags and defaults | 0.85 m | 3.26 m | 45.4 % |
| DMP 1G, 1 m shrink and 12 samples (992 measured) | 0.89 m | 2.31 m | 59.4 % |
| DMP 1G with the small-footprint rule (1867 measured) | -0.04 m | 1.38 m | 79.4 % |
| of which measured | -0.49 m | 0.87 m | 89.1 % |

## Consequences

The fixtures use `--dem`, so their output and the determinism hash are unchanged.

Switzerland, Zurich-West (8.500,47.385,8.512,47.393, flat): the Rust measurement agrees with an
independent Python measurement on the same tiles (90.4 % within 2 m, median -0.13 m), but both
differ from our swissBUILDINGS3D heights by a median of -2.4 m (only 21 % within 2 m; OSM
heights 64 %). Our LoD2 height is the roof top above the lowest GroundSurface vertex, and the
LoD2 epoch differs from the 2024 lidar (a 72 m LoD2 tower is 21 m in the lidar). Checked on
2026-12-07 against the raw sheet 1091-14 (235 buildings): swissBUILDINGS3D roofs agree with
the lidar (roof top minus lidar maximum, median +0.52 m), but the GroundSurface lies a median
3.14 m below the lidar ground around the building, so our Swiss LoD2 buildings were about 3 m
too tall. Fix: Swiss LoD2 buildings now stand on the lowest swissALTI3D terrain point of their
footprint (2 m COG per km, same agency and height datum, found through STAC, about 1 MB per
km2); the GroundSurface is only the fallback. After the fix, lidar against our LoD2 heights:
Zurich old town (1526 buildings) bias -3.21 m -> -0.61 m, within 2 m 9.2 % -> 68.4 %;
Zurich-West (278) bias -0.81 m -> +0.45 m, within 2 m 27.3 % -> 58.6 %.

Austria, Vienna: no independent 3D reference was reachable (the city's building-body WFS
FMZKBKMOGD answered with a server error on 2026-12-07, and the LoD2 roof model has no direct
download), so measured heights were compared with OSM `height` tags, which are mapped
independently of the BEV lidar: Innere Stadt (16.365,48.205,16.378,48.213) 883 buildings,
median -0.12 m, MAE 2.46 m, 74 % within 2 m; Favoriten (16.395,48.175,16.41,48.185) 479
buildings, median +0.56 m, MAE 2.93 m, 47 % within 2 m. The near-zero median shows the
georeference and decoding are right; the spread is mostly in the OSM tags.

