# 0025 - Junction clusters and junctions that follow the slope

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
