# 0021 - Measured building heights from a local surface model

Date: 2026-12-06. Status: accepted.

## Context

M19 measured building heights in the Bratislava old town against lidar: mean absolute error
5.25 m, and even buildings with `building:levels` came out about 3.5 m too low. On the rural
fixture 99.6 % of building heights are style defaults.

## Options checked

- **Overture buildings** (GeoParquet, bbox range reads): in the old town 144 of 1555 buildings
  have a height, on the rural fixture 2 of 1780; the sources are OSM and Microsoft ML footprints.
  No gain in Slovakia: not built. It can be revisited for countries where Overture carries
  Esri or national heights.
- **National surface models per area**: Slovakia publishes its lidar DSM only as one file per
  lot (Bratislava 7.5 GB) or by e-mail export; there is no anonymous per-area access. A runtime
  download is therefore not possible.
- **Local surface model file**: works for any open national DSM the user downloads once.

## Decision

- `--surface-model <GeoTIFF>` (and `--surface-epsg` when the file has no EPSG key). Supported
  grids: lon/lat, UTM and ETRS89-TM zones, S-JTSK Krovak (EPSG 5514/8353, own implementation with
  the 7-parameter Helmert shift; within 1 m of PROJ). Only the window over the area is decoded,
  tile bands in parallel.
- Per building mass: 90th percentile of surface minus ground inside the footprint shrunk by 1 m
  becomes the total height; the roof keeps its shape. Ground is our terrain plus the datum offset
  (mode of surface minus terrain over the area); when the terrain itself contains roofs (GLO-30,
  a DSM given as `--dem`) the 10th percentile of a 1.5-8 m ring around the footprint is used.
  Sampling uses one affine fit of the projection per building.
- Measured heights win over tags (`Provenance::Measured`).
- Defaults recalibrated on the old-town lidar fit (3.4-3.5 m per storey there): level height
  3.0 -> 3.2 m, ground extra 0.5 -> 1.5 m. Not 3.4 m, because modern buildings have lower storeys.

## Consequences

- Old town with the DMP 2.0 file: mean abs error 5.25 -> 0.35 m, 93.5 % within 2 m, 1826 of
  1842 masses measured. This uses the same lidar as the reference, so it checks the pipeline
  (projection, datum, sampling), not an independent truth.
- Without a surface model (independent of the reference): 5.25 -> 4.55 m from the new defaults.
- Cost: +0.4 s on 2 km2 of 0.5 m lidar (0.2 s read, 0.23 s measuring), only when the flag is used.
  CI fixtures unchanged.
- Rural fixture: its lot (LOT28) is not published yet; the defaults stay the only source there.
