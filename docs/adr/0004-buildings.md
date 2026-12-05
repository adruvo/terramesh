# 0004 - Building meshes

Date: 2026-12-05. Status: accepted.

## Decisions

1. **Walls stand on the lowest terrain along the outline**, sampled at least
   every 2 m, and reach 0.3 m below it, so no wall floats on slopes. All parts
   of a building share this reference so `building:part` volumes line up.
2. **Roofs as a height function over the minimum rotated rectangle.** Each
   shape (flat, skillion, gabled, hipped, pyramidal) has up to four planar
   regions; every region is clipped with the footprint (`geo` boolean ops)
   and triangulated with earcut. This works on any footprint, though a
   courtyard block still gets one ridge; proper roofs for complex footprints
   come with the straight skeleton in M5. Other shapes map to the closest:
   gambrel, saltbox, round -> gabled; half-hipped, mansard -> hipped;
   dome, onion -> pyramidal.
3. **Wall tops follow the roof function**, split where an edge crosses a
   region border, so gable ends close without a separate gable mesh.
4. **Defaults when `roof:shape` is missing:** small buildings of a pitched type
   get gabled roofs; larger ones of those types get hipped roofs when the
   footprint is nearly rectangular (fill >= 0.85), at most 18 m wide and at most
   6 storeys. Pitch height comes from a 35 degree slope over half the short side.
   All of it is configurable in `assets/styles/default.toml`.
5. **Procedural textures, written by Terramesh** (no third-party assets):
   four facades (residential, commercial glass, industrial panels, stone) of one
   window bay by one storey, and two roof textures. Walls are near white and
   tinted by the material colour (tag `building:colour`, else a plaster palette
   chosen by id hash). Facade UVs are snapped to whole bays and storeys.
   Every texture (facades, roofs and the road surfaces) is a 256 px PBR set
   built from albedo, height and roughness layers: base colour, a tangent-space
   normal map from the height field (OpenGL style, green up) and a glTF
   metallic-roughness map, so windows read as recessed glass and roofs as tile
   rows. The sets are generated in parallel on a side thread while the level
   is built and cached per process (about 20-30 ms, off the export path).
   Colours are quantised to 5 bits per channel so materials are shared.
6. **One building mesh per chunk** with one primitive per material; a building
   belongs to the chunk of an interior point of its outline.
7. **Streaming GLB write**: the binary chunk is written straight to a
   buffered file instead of being copied, which cut peak memory for 25 km² from
   808 MB to 585 MB.

## Measurements

Bratislava 17.07,48.12,17.14,48.165: 16,457 buildings (18,554 masses),
511k building triangles, built in about 0.1 s; whole run 5.6 s.
