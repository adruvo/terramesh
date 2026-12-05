# 0005 - Roads, bridges and railways

Date: 2026-12-05. Status: accepted.

## Decisions

1. **Height profiles per edge, pinned at nodes.** Every road edge is densified
   to at most 4 m, the terrain is sampled along it, smoothed with a 12 m
   window, pinned to the node heights at both ends (blended over up to 40 m)
   and grade-clamped forwards and backwards (6 % motorway, 9 % primary and
   secondary, 14 % others, 25 % paths, 60 % steps). All edges meeting at a
   node share its height, so junctions are flat and seamless.
2. **Terrain follows the roads, not the other way round.** The corridor
   (carriageway, sidewalks and 0.5 m) is written into the heightfield 0.3 m
   below the road surface; a 6 m smoothstep shoulder blends back to the
   original terrain, which gives embankments and cuts. Where corridors
   overlap, the nearest centre line wins. Road meshes sit 5 cm above their
   profile, so they never float and never fight with the ground.
3. **Ribbons with miter joins** (miter length capped at 2x) and arc-length
   UVs; v runs along the road. Multi-lane roads use a lane texture where u
   counts lanes, so lane lines come from the texture, not from decals.
4. **Junctions:** edges are trimmed at nodes with three or more edges by the
   widest half width plus 1 m; the junction is the convex hull of the
   trimmed ends. Sidewalks stop 2 m further back so they do not cross the
   junction. Indoor and upper-level ways are dropped (`indoor=yes`,
   `level` other than 0, `highway=corridor`).
5. **Bridges:** the deck clears the ground by 5 m per layer and ramps down at
   most 8 % to both end nodes; nodes used only by bridges sit on the deck.
   Deck, side walls up to 0.9 m and square piers every 25 m where the deck is
   more than 2 m above ground. **Tunnels** are not drawn in this release.
6. **Railways** get their own profile (4 % grade, 40 m smoothing), a corridor
   and a ballast-sleeper-rail texture; tram tracks are drawn on the street
   surface.

## Junction review (Done when check)

`terramesh generate --debug` writes `debug/junctions.json`;
`tools/screenshots/junction_sheet.py` renders 50 random junctions of the old
town top-down (`docs/screenshots/m4-junction-review.jpg`, seed 1). First
pass: 5 of 50 wrong (10 %, not under the limit). Fix: where vehicular roads
meet, only they shape the junction hull and set the trim radius; footways and
paths join it without widening it over verges. Second pass on the same 50:
4 of 50 wrong (8 %): #2 and #16 where tram or rail tracks cross a road at a
platform, #29 and #43 where the halves of a dual carriageway build
overlapping hulls. The dual carriageway merge below fixes the last two.

## Deferred

- Dual carriageway merge and short-link collapse (fixes most remaining
  junction errors), crossings and stop lines as decals: M4 follow-up, done
  before M9.
- Tunnel portals and grade through the hill: M9 (engine import checks).
- osm2streets width rules are approximated by our `default.toml` table, not
  ported; lanes, sidewalks and widths come from the tags we already parse.

## Benchmark

25 km² Bratislava: 6.8 s total (5.6 s before), +21 %. Accepted: roads,
sidewalks, bridges and railways are new output (about 140 thousand triangles
in the old town alone), the terrain conforming pass is 0.4 s and export grows
with the new meshes. Peak RAM 920 MB (585 MB before) because road meshes for
all chunks are built before export; streaming them per chunk is planned with
the M7 chunk pipeline.
