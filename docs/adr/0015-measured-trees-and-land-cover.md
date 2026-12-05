# ADR 0015 - Trees from a canopy height model, land cover from WorldCover

Status: accepted (2026-12-05), milestone M13 of [plan-realism.md](../plan-realism.md)

## Context

The owner wants levels that match the real place with minimal differences. 1.0 filled mapped
forests, parks and scrub with random trees of random height and left everything OSM does not map
as grass: forests had no real structure, single trees in gardens and along streets were missing
unless mapped, and unmapped land was bare. A first attempt generated street trees and lamps by
spacing rules; it was dropped before release because invented objects are differences from reality.

## Decision

1. **Trees from Meta / WRI Canopy Height Map v2** (CC BY 4.0, about 1 m, zoom-10 Web Mercator COG
   tiles named by quadkey, uint8 metres). `tm-landcover` reads only the 512 px internal tiles the
   area touches over HTTP range requests (`Cog`, `Cache::fetch_range`), cached for a year.
   - Individual trees: local maxima of the 3 x 3 smoothed model, at least 2 m, highest within a
     radius of 1.5 m + 8 % of the height.
   - At this resolution closed stands blur into one surface, so every 3.5 m cell whose highest
     point is at least 5 m and has no tree within 3.5 m gets one (closed canopy stays closed).
   - Each tree keeps its measured height (model scaled to it). Below 4 m it is a bush. The kind
     comes from OSM: needle-leaved forest gives conifers, mixed forest a 45 % share, else broadleaf.
   - Points inside building footprints are dropped (the model misreads some roofs); points on
     water, roads and rails too. A mapped OSM tree replaces a measured one within about 3 m.
   - When trees are measured they replace the random fill completely. `--canopy false`, `--dem`
     (offline or fixture input) or an unreachable source fall back to the 1.0 random fill.
2. **Species from OSM**: `genus` (or the first word of `species`) picks conifer or the round,
   tall or wide crown, for mapped trees.
3. **ESA WorldCover 10 m 2021** (CC BY 4.0, 3 x 3 degree COGs, EPSG:4326) is the background of
   the ground classification: OSM land use is drawn on top as before, WorldCover decides only where
   OSM has nothing (tree cover to forest, shrub to scrub, grassland to meadow, cropland to
   farmland, built-up to urban, bare to rock, wetland; water stays to OSM). Sampled on a 4 m grid
   with a 3 m positional jitter so its 10 m pixels do not show as squares. `--landcover false`
   turns it off. Forest from WorldCover also gets the canopy removal of ADR 0014 on GLO-30.
4. **Soft natural borders**: ground texels of vegetation and soil near a different class blend with
   their natural neighbours over 2 m; roads, paving and water keep crisp edges.
5. Credits: both datasets are added to `CREDITS.txt` only when they contributed.

## Consequences

- Rural fixture with live data: 259,000 measured trees instead of 129,000 random ones; forests have
  real gaps, edges and heights; gardens, river banks and field edges get their real trees.
- Speed: the canopy step costs about 0.35-0.45 s on the 13 km2 rural area (read 80 ms, maxima 50 ms,
  fill 90 ms, placement and projection the rest) and more export for twice the trees; with
  instancing the GLB stays small. Total rural run with live data 1.7 s (1.1 s with `--canopy false`).
  First run downloads about 4 MB of canopy tiles and about 1 MB of WorldCover for such an area.
  This is above the 10 % speed rule and accepted because exact tree positions are what the owner
  asked for; `--canopy false` restores the old speed.
- The benchmark fixtures use local `--dem` files, so canopy and WorldCover are off there: the CI
  benchmark measures the soft borders only (+4 %).
- Not done: Canopy height for forest density outside the model's coverage (it is global), crown
  width from the model (all crowns scale with height), conifer or broadleaf from the model itself.
