# 0006 - Roofs on any footprint

Date: 2026-12-05. Status: accepted.

## Context

M3 drew roofs as a height function over the minimum rotated rectangle. That
is right for plain rectangles but gives one ridge across L, T and courtyard
blocks, which is the known weakness of other generators (OSM2World on
L-shaped gabled houses).

## Decisions

1. **Straight skeleton from `geo-straight-skeleton` 0.1.1** (MIT OR
   Apache-2.0, pure Rust, no dependencies, checked by its authors against
   CGAL). We evaluated it as the plan asked: it passes our golden tests and
   one hour of fuzzing (below), so we do not write our own Felkel-Obdrzalek.
   `straight-skeleton` (GPL-2.0) was ruled out by licence.
2. **Height from skeleton time through a profile.** Each skeleton face
   belongs to one footprint edge; a vertex at time `t` gets `profile(t)`.
   Profiles are piecewise linear and faces are split into bands at the
   breakpoints, so every band is planar:
   - hipped: one slope `k = max(H / t_max, tan 25°)`, capped at the roof
     height `H`. Large courtyard blocks get a flat top instead of a
     very shallow roof;
   - mansard and gambrel: a steep lower slope to 70 % of `H` at 30 % of the
     reach, then a shallow one.
3. **Gables from hip ends.** For gabled, gambrel and saltbox roofs the
   triangular end faces whose apex is not shared with another candidate are
   turned into vertical gables: the apex moves onto the footprint edge,
   which keeps the neighbouring faces planar and extends the ridge to the
   wall. The gable is a wall-material polygon that follows the profile. This
   gives correct L, T and U shapes. Half-hipped moves the apex half way.
   Saltbox is drawn as gabled (asymmetric slopes are not supported).
4. **Radial roofs.** Pyramidal, dome and onion roofs on footprints within
   5 % of their convex hull are rings scaled towards the centroid (dome: a
   quarter circle in 8 steps, onion: a bulging 8-step profile). Other
   footprints get a skeleton hip.
5. **Fallback chain:** skeleton (or radial) -> skeleton hip with the same
   profile for non-rectangular footprints -> the M3 rectangle method ->
   flat. A skeleton result is rejected when it has non-finite points, more
   than 6,000 triangles, or does not cover the footprint area within 2 %.
   Footprints with more than 600 points skip the skeleton. The crate is
   called inside `catch_unwind`, so a panic there can only lose one roof.
6. **Tags.** `roof:orientation=across` and a `roof:direction` on gabled,
   gambrel, saltbox and round roofs use the rectangle method, which turns
   the ridge across the slope direction. `roof:angle` (5-85°) sets the
   height from the wing depth when `roof:height` and `roof:levels` are
   missing. Round roofs are barrel vaults in 8 strips.
7. **Default roofs by type and size.** L, U and courtyard blocks up to
   8,000 m² with a wing depth up to 18 m (depth = short side for rectangles,
   about 2 x area / perimeter otherwise) now get hipped roofs, which makes
   old towns look right (`pitched_max_block_area` in the style).

## Done when

- Golden tests: 12 shapes on 5 footprints (rectangle, L, T, octagon,
  courtyard) in `crates/tm-geom/tests/golden/roofs.txt`, each also checked
  to cover its footprint.
- L-shaped gabled: unit test (two gables at full height, ridge reaching the
  end wall) and `docs/screenshots/m5-l-shapes-*.jpg` from
  `cargo run --release --example roof_gallery -- out.glb l`.
- Fuzzing: see the result line below.

Fuzz result (2026-12-05, release, 1 h, seed 2654435769): 19 092 216 footprints, skeleton ok 17 587 135, roofs built 16 999 536, no panic.
