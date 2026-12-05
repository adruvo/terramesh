# ADR 0014 - Mapterhorn as the default elevation, canopy removal on GLO-30

Status: accepted (2026-12-05), milestone M12 of [plan-realism.md](../plan-realism.md)

## Context

1.0 used only Copernicus GLO-30: 30 m, and a surface model, so forests stood on humps about 12 m
high and the whole 1x1 degree tile (about 43 MB) was downloaded for any area. Mapterhorn
(mapterhorn.com, code BSD-3, no own licence on the data) serves GLO-30 everywhere plus national
terrain models where countries publish them: 1 m in Slovakia, Austria, most German states,
Poland; 0.25-0.5 m in Switzerland and France; 5 m in Czechia and the Netherlands.

## Decision

1. `--elevation mapterhorn` is the default (`copernicus` stays, `--dem` overrides both). Tiles:
   `https://tiles.mapterhorn.com/{z}/{x}/{y}.webp`, Terrarium-encoded lossless WebP, 512 px,
   decoded with `image-webp` (MIT OR Apache-2.0). Cached for 30 days.
2. Zoom: the coarsest zoom whose pixels are at most the terrain spacing (zoom 15-16 for 2 m in
   Central Europe), capped by the highest zoom of the PMTiles block covering the area
   (`download_urls.json`), at most 12 where only GLO-30 exists, and lowered while the area needs
   more than 256 tiles. A missing tile (404) is filled from its nearest parent.
3. Credits: `coverage-index.pmtiles` (1.5 MB, read with a small PMTiles v3 reader) lists per
   zoom-12 tile the sources used there with name, producer, licence and website. Every source of
   the tiles over the area goes into `CREDITS.txt` and `asset.copyright`. This may list a
   neighbouring country's source near a border; it never misses one.
4. If the finest source of the area is 10 m or coarser (GLO-30 only), the data is treated as a
   surface model: the 3x3 opening of ADR 0003 and the canopy removal below are applied.
5. If Mapterhorn cannot be reached the run falls back to Copernicus GLO-30 with a warning.
6. Canopy removal for surface models: inside OSM forest the heights drop by 16 m, ramped in with
   a smoothstep over 45 m from the forest edge (chamfer distance on the heightfield). The depth
   was measured on the rural fixture against the 1 m Slovak LiDAR: forest bias +12.4 m without,
   +5.2 m at 12 m depth, +2.8 m at 16 m depth (mean absolute error 12.6 -> 7.6 m).

Not done, with reasons:
- Copernicus range reads: Copernicus is now only the fallback, and Mapterhorn already fetches only
  the tiles of the area.
- Outlier removal: national LiDAR terrain models are already filtered; spikes in GLO-30 are the
  buildings the opening removes. Revisit if a user reports spikes.

## Consequences

- Old-town fixture without `--dem`: 25 tiles at zoom 16 (0.8 m per pixel), first run +0.35 s for
  downloads, warm runs as fast as Copernicus (0.33-0.35 s). Rural fixture warm: ground stage
  0.94 s instead of 1.18 s (no whole-tile GeoTIFF decode).
- Zurich (swissALTI3D 0.5 m, Kanton Zürich 0.25 m) and Munich (Bayern DGM1) work; Split (GLO-30
  only, zoom capped at 12) gets the surface-model treatment.
- Benchmark fixtures use local `--dem` files and do not change.
