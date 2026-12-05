# 0007 - Water, land cover and vegetation

Date: 2026-12-05. Status: accepted.

## Decisions

1. **Waterways run downhill by construction.** Every river, stream, canal
   and ditch is densified to 4 m; its surface is the lowest terrain across
   the bed minus 0.3 m, made monotonic (never rising) in drawing direction,
   which in OSM is the flow direction. The bed (depth 12 % of the width,
   0.4-3 m) is cut with the road corridor code in lower-only mode with a
   bank of 60 % of the width, so terrain is only ever cut, never raised.
2. **Water areas.** An area crossed by rivers or canals (or by streams when
   there are none) takes its surface from the nearest point of those lines,
   so river areas slope with the river and side streams cannot lift it.
   Other areas are lakes at the lowest shore height minus 0.3 m. Terrain
   inside is lowered to 0.2 m below the surface at the shore and 1.8 m at
   6 m from it (chamfer distance). Surfaces are triangulated per chunk from
   the area clipped to the chunk, with shores densified to 16 m; waterways
   without an area get a ribbon.
3. **Order in the Ground stage:** water levels and road profiles from the
   original terrain, then road conforming, then river beds and water areas
   (lower only), then rock on slopes, then vegetation on the final terrain.
4. **Rock on slopes:** open ground steeper than 40° becomes rock in the
   ground texture; forests stay.
5. **Vegetation placement** is a global jittered grid of 7 m keyed by
   world position and hashed (no RNG state), so it is identical across runs,
   independent of the chunk size and stable when the area grows. A
   candidate is kept when the zone raster (forest by `leaf_type`, orchard,
   scrub, park) allows it and the ground class at the point and on a 2.5 m
   ring (1 m for bushes) is open ground. Roads, paths, rails, water,
   buildings and paved areas are painted over forests in the ground
   classification, so no tree stands on them. Forests: 85 % of cells,
   mixed forests 45 % conifers; scrub 50 % bushes; parks and grass 6 %;
   orchards one tree per cell centre in rows. Mapped `natural=tree`, tree
   rows (every 8 m), street lamps, benches and waste baskets are added.
6. **Models and instances.** Low-poly models built in code (18 triangles
   per tree), merged per chunk with one 32 x 32 palette texture (Godot
   ignores vertex colours). `instances.json` lists every instance by kind
   as `[x, y, z, yaw, scale]` in glTF axes, for engines that place their
   own models (MultiMesh, foliage tools). True GPU instancing
   (`EXT_mesh_gpu_instancing`) is left to the engine profiles in M7,
   because Godot 4 does not import it.

## Done when

- Rural fixture (Strečno): forests, fields and the Váh with its side
  streams, see `docs/screenshots/m6-*.jpg`.
- Downhill: unit test on a river over a bump (profile never rises, the
  bump is cut through).
- Identical across runs: two full runs give byte-identical `level.glb` and
  `instances.json`; `tests/vegetation_fixture.rs` also compares two
  placements.
- No trees on roads or in buildings: `tests/vegetation_fixture.rs` checks
  all 129 thousand trees of the rural fixture against road centre lines
  with their widths, building outlines and water areas (tunnels excluded,
  trees above them are correct).

## Deferred

- ESA WorldCover for land cover OSM does not map: needs range reads of
  cloud-optimised GeoTIFFs; moved to M8 together with the other
  elevation and land cover sources. OSM land use covers the fixtures.
- Coastline handling (`natural=coastline`): no coast in the fixtures;
  moved to M8 with the larger test areas.
