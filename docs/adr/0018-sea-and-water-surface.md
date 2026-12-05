# ADR 0018 - Sea from coastlines, rippled water, dry stream beds

Status: accepted (2026-12-05), milestone M16 of [plan-realism.md](../plan-realism.md)

## Context

1.0 had no sea: OSM maps the sea only through `natural=coastline` lines, not as areas, so coastal
levels showed bare sea floor. Water was a flat matte colour, and seasonal streams were drawn as
full water.

## Decision

1. **Sea polygons from coastlines** (`tm-mapdata/src/coast.rs`), vector based, no raster step:
   - coastline ways are joined by shared nodes into chains;
   - chains are cut where nodes are missing (outside the read area) and each open piece is extended
     to the nearest point of the work rectangle;
   - from the end of one piece, walking clockwise round the rectangle to the start of the next
     piece encloses the sea (OSM coastlines keep land on the left);
   - closed counter-clockwise rings are islands and are cut out; with only islands, the whole
     rectangle minus the islands is sea;
   - the result is ordinary water areas (`osm_id` 0) at sea level (0 m in Mapterhorn, GLO-30 and
     national models), so carving, ground texture and meshing are the same as for lakes.
2. **Water material**: a procedural 8 m wave normal map (six crossing wave trains with whole
   periods per tile, seamless), low roughness, the old water colour. Transparency is not used:
   not every engine sorts it the same way, and the carved bed already darkens deeper water.
3. **`intermittent=yes` waterways** keep their carved bed and get a stony ground texture instead
   of a water ribbon.

## Consequences

- Split works: harbour, piers and the riva sit at the right place on the sea.
- Speed: no measurable change on the fixtures (rural 1.11-1.19 s, old town 0.42 s).
- Limits: a coastline broken in OSM (a gap inside the area) can make the walk pick a wrong next
  piece; tides are not modelled; no foam or shore waves; no transparency or depth tint.
