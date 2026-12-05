# 0009 - Scale and speed: tiles, extract cache, allocator, determinism

Date: 2026-12-05. Status: accepted.

## Measurements

8-core class desktop (16 threads), Windows, `slovakia-latest.osm.pbf`,
Copernicus DEM cached. Total time and peak memory (`--benchmark`).

| Area | Before M8 | After M8, cold OSM cache | After M8, warm OSM cache |
|---|---|---|---|
| 25 km² Bratislava | 9.7 to 10.2 s, 1.36 GB | 7.8 to 8.8 s, 1.29 GB | 4.0 s, 1.2 GB |
| 100 km² (9 tiles) | 19.6 s, 4.35 GB, one 1.1 GB GLB | 14.9 s, 1.27 GB | 10.5 s, 1.39 GB |
| 400 km² (25 tiles) | - | 37.3 s, 2.49 GB | - |

The architecture targets (25 km² under 2 min, under 4 GB) are met by a wide
margin. 100 km² fits a 16 GB machine with more than 10 GB to spare.

## Decisions

1. **Tiled output.** Above 576 chunks (about 38 km² at 256 m chunks) the
   level is written as `tiles/tile_X_Y.glb`, 16 x 16 chunks each (4 km at
   256 m chunks), listed in `manifest.json` under `files.tiles`.
   `--tile-chunks N` overrides (0 = one file). Each tile is built and
   written, then dropped; tile k + 1 is built while tile k is written.
   Geometry that crosses a tile edge is cut per chunk exactly as before, so a
   tiled level is the same geometry as a single file.
2. **Derived-data cache for the OSM extract.** Key: file path, size,
   modification time, the read box and a format version. Value: the
   extracted `OsmData` (postcard + lz4 in `cache/derived/osm`). A rerun of
   the same area, the common case while tuning style or profile, skips the
   4 s country scan (0.1 s). `terramesh cache clear` removes it.
3. **mimalloc** (MIT) as the global allocator: 4 % faster on 100 km², peak
   memory +7 %. Kept because speed comes first.
4. **Parallel collision boxes and a bounding-box prefilter** before the
   interior point test for buildings: per-tile building work no longer
   scans every building's interior point.
5. **Determinism in CI** on Linux, Windows and macOS:
   `tools/determinism/check.sh` generates a fixture with a cold cache, a warm
   cache and a single thread and requires byte-identical files. Output is
   also unchanged by this milestone's refactors (old-town hash
   `5110114fc721c652` before and after). Cross-platform identity is not
   required (libm differs between platforms); the hash is printed per
   platform for comparison.

## Gap, explained

Memory still grows with area (about 5 MB per km²) because the heightfield
(2 m) and ground grid (1 m) cover the whole level: road and water
conforming need neighbours across tile edges. That allows about 2 500 km²
in 16 GB. A tiled ground stage with overlap would make memory flat; it is
not needed for the 1.0 use cases (city districts and landscapes up to a few
hundred km²) and is left for after 1.0.

Pass 1 of the PBF scan (2 s for Slovakia) decodes every node blob. A
blob-level spatial index would speed up first runs of new areas; the cache
covers repeated runs, so this is deferred.
