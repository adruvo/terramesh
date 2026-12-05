# 0003 - Terrain, ground textures and the GLB writer

Date: 2026-12-05. Status: accepted.

## Decisions

1. **Copernicus tiles are downloaded whole and cached** (about 43 MB per 1x1
   degree) instead of HTTP range reads. Only the window around the area is
   decoded (tiles of 1024x1024 px). A repeat run reads from the cache; the
   first run for Bratislava downloaded one tile in under 2 s. Range reads can
   come later if users ask for one-off areas spread over many tiles.
2. **Surface model clean-up.** GLO-30 is a surface model (buildings, trees).
   A 3x3 morphological opening on the 30 m source removes peaks narrower than
   about 60 m (buildings) before resampling. Forest canopy remains; removing
   it with land cover data is left for M8 polish.
3. **Grid alignment.** The heightfield covers whole chunks; samples per chunk
   side are `chunk_size / spacing + 1` and must be `2^k + 1` (256 m / 2 m =
   129). The exact projection is computed on a 16-sample lattice and
   interpolated in between.
4. **RTIN from the paper**, with infinite error on border midpoints so chunk
   borders are always full resolution and neighbours share their edge
   vertices exactly. Normals come from the full heightfield. Max error:
   fast 1.0 m, normal 0.3 m, high 0.1 m.
5. **Ground colour as a texture, not vertex colours.** One 256x256 px (1 m per
   pixel) PNG per chunk, embedded in the GLB. Vertex colours were tried first:
   RTIN's large flat triangles smeared roads into blobs, and Godot 4.7's glTF
   import ignores `COLOR_0` unless a material is patched. Textures look sharp
   and import as-is in Godot and Blender. Ground classes come from map areas,
   building footprints (paved), roads and railways rasterised at 1 m.
6. **Own GLB writer on `serde_json`** instead of `gltf-json`: that crate has
   had no release since 2024 and we write a small subset. Every output is
   checked with the Khronos glTF validator during development (0 errors,
   0 warnings on the fixtures and on 25 km² of Bratislava).

## Deferred from the M2 plan

- Mapterhorn PMTiles and AWS Terrarium readers: Copernicus plus local GeoTIFF
  cover the first release; the other two move to M8.
- ESA WorldCover land cover outside mapped areas: moved to M6 (vegetation),
  where it also drives forest placement.
- Import tests in Unity and Unreal: neither is installed on the development
  machine. The GLBs pass the Khronos validator; real imports are checked in M9
  (engine profiles).
