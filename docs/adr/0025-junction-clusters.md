# 0025 - Junction clusters, road markings and mapped street objects

Date: 2026-12-06. Status: accepted.

## Context

The M4 junction review (ADR 0005) left 4 of 50 old-town junctions wrong: #2 and #16 (tram or
rail tracks crossing a road at a platform) and #29 and #43, where the halves of a dual
carriageway built overlapping junction hulls. Reviewing again for M24 also showed the ground's
road paint through junctions on slopes: a hull was flat at its node's height while the terrain
followed the roads joining it, and paths that only join a junction were trimmed by its radius
without reaching its hull.

## Decision

- **Clusters** (`junction_geometry` in tm-geom road.rs): two junction nodes merge when a
  vehicular edge joins them that is one way or a link and at most 15 m long (a dual
  carriageway crossing), or when their trim discs overlap. A cluster may not grow beyond a
  30 m bounding box diagonal, which keeps tram yards and long junction chains apart. One
  convex hull covers the cluster; edges inside it are still drawn below the hull.
- **Sloped hulls**: every hull corner keeps the road height where its edge was trimmed; the
  hull is a fan from the cluster centre (mean height) to those corners.
- **Terrain under junctions**: `junction_spokes` gives profiles from the centre to each corner
  and along the hull ring; they are conformed like roads (1 m flat, 4 m shoulder), and road
  corridors reach 1.5 m beyond the kerb (was 0.5 m) to cover hull corners on the diagonal.
- **Joining paths** (footways at vehicular junctions) are trimmed where they leave the hull
  instead of by the junction radius.
- Crossings sit 8 cm above the road (was 3 cm) so sloped hulls never cover them.

## Result

Same 50 junctions, seed 1 (`docs/screenshots/m24-junction-review.jpg`): #29 and #43 fixed;
wrong are #2 and #16 (tracks at platforms, unchanged) and #25 (small road paint patches between
two hulls): 3 of 50 (6 %, was 8 %). Old town fixture 650-680 ms (before 640-650 ms, +3 %); road
triangles 213170 -> 210886.

## Markings and street objects (M24 part 2)

All of these come only from mapped OSM data; nothing is placed where it is not mapped.

- **Lane lines** are geometry (white strips 12 cm wide, 8 cm over the road), no longer part of the
  lane texture (it keeps only darker wheel tracks). Drawn when `lanes` is tagged or the road is
  tertiary or above, unless `lane_markings=no`. Lanes split by `lanes:forward`/`lanes:backward`
  (default half each); dashed 3 m / 6 m between lanes of one direction; the centre line is
  dashed, solid with `overtaking=no` and double solid on roads of four or more lanes. Right-hand
  traffic is assumed (all reference areas are in continental Europe). No edge lines: they are not
  tagged and many urban streets have none.
- **Turn arrows** from `turn:lanes` (`:forward`/`:backward` on two-way roads) when the value count
  matches the lane count: through, left and right (and slight/sharp) shapes, combined per lane,
  11 to 6 m before the end of the lanes.
- **Stop lines**: 0.4 m bars across the inbound lanes where a road meets a junction with a
  `highway=traffic_signals` node within 12 m, and both sides of a signal further than 12 m from
  any junction (one side on one-way roads).
- **Kerbs**: `sidewalk:<side>:kerb`, `kerb:<side>` or `kerb` set the kerb height (raised 15 cm,
  rolled 8, lowered 3, flush 0); untagged kerbs stay raised.
- **Tunnel portals**: concrete pillars, header and head wall with a dark opening where a road or
  railway tunnel joins an open way.
- **Power**: `power=tower` (lattice tower, cross arm at 20 m) and `power=pole` models turned across
  their line; wires of `power=line` (three conductors) and `power=minor_line` (two) between the
  supports with 3 % sag.
- **Bus stops**: a sign at the kerb (or at the platform node); a glass shelter behind it when
  `shelter=yes`, facing the road.
- **Buildings**: `building:material=glass|mirror` gets a glass curtain wall facade;
  `man_made=chimney` nodes become chimneys scaled to their tagged height.
- The OSM extract cache version is now `osm-extract-2` (more tags kept).

Not done, and why: dormers, roof chimneys and cornices are almost never tagged (adding them
everywhere would invent detail, which the project avoids); surveyed LoD2 roofs (ADR 0024) already
carry dormers where the data has them. The courtyard flat-roof rule moves to M25.

Cost: old town 645-665 ms (unchanged), road triangles 210886 -> 216083 (+2.5 %).
