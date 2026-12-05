# ADR 0017 - Street detail only where it is mapped

Status: accepted (2026-12-05), milestone M15 of [plan-realism.md](../plan-realism.md)

## Context

Streets had carriageways, sidewalks and rails but no barriers, no crossings and only lamps,
benches and bins as props. The owner's rule is minimal difference from reality, so street detail
comes from mapped objects only, never from spacing rules.

## Decision

1. **Barriers as geometry** from `barrier=*` lines: walls (0.3 m thick), city walls (1.8 m),
   retaining walls (0.4 m, at most 1 m above ground), fences and guard rails (thin, dark metal),
   hedges (1 m, green). Height from `height`, else the style default. They follow the terrain
   with their foot 0.5 m in the ground so slopes leave no gap.
2. **Zebra crossings** at `highway=crossing` nodes with markings (`crossing:markings` other than
   `no`, or `crossing=marked|zebra|uncontrolled|traffic_signals`) on a road for vehicles within
   1.5 m: a 4 m band across the carriageway with a new zebra texture (50 cm bars, worn ends).
   Unmarked crossings get nothing.
3. **Traffic signals and bollards** as instanced models at their mapped nodes. Signals are mapped
   on the centre line, so the pole moves to just beyond the right edge of the nearest road.
4. `crossing:markings` is read from OSM.

## Consequences

- Old town (live data): 28 crossing meshes, 30 wall, 29 fence and 11 hedge chunk meshes.
- Speed: rural fixture 1.21 s (M14 1.28 s), old town 0.43-0.46 s (M14 0.41 s), within 10 %.
- Deferred: lane lines from `lanes:forward/backward`, stop lines, turn arrows, raised kerbs,
  dual carriageway merge and the two open junction cases (#29, #43), tunnel portals, power lines,
  bus stops. The milestone's "fix the two open cases" item is not done and stays open.
