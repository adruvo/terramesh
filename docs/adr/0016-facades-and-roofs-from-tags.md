# ADR 0016 - Shop fronts, panel blocks and roof materials from real tags

Status: accepted (2026-12-05), milestone M14 of [plan-realism.md](../plan-realism.md)

## Context

Every wall of a building used one facade texture, whatever was inside. The owner wants
levels that match the real place with minimal differences, so the facade should follow what is
mapped, not a random pick.

## Decision

1. **Shop fronts only where a business is mapped.** A building gets a shop-window ground
   floor when it has a `shop`/business `amenity` tag itself, or a node with one lies inside
   it or within 1.5 m of its outline (shops are often tagged on entrance nodes). The lowest
   storey of each ground-standing mass (5 m or taller) is split off as its own wall band with a
   shopfront texture (fascia band, large glazing, plinth), tinted by the building colour.
   Nothing is generated where no shop is mapped.
2. **Prefab panel blocks**: `building:material=panel`, or blocks of flats with at least 7 levels
   whose `start_date` (when tagged) is 1955-1995 and whose material is not something else, get a
   panel facade (joint grid at bay and storey, wide three-pane windows, renovation pastels).
   `start_date` is now read (`Building::year`).
3. **Roof materials from `roof:material`**: metal, tin, zinc, steel and copper give standing-seam
   sheet metal (partly metallic; copper tinted green), slate gives dark slate, tiles stay tiles.
   `roof:colour` still wins.
4. Four new 256 px procedural textures (CC0, our own code): `FacadeShop`, `FacadePanel`,
   `RoofMetal`, `RoofSlate`.
5. The Godot screenshot tool takes an optional look-at offset (east, north in metres) for
   street views.

## Consequences

- Old town (live data): 24 shop-front materials, copper and metal roofs where tagged; Petrzalka
  reads as a panel estate.
- Speed: rural benchmark 1.28 s (M13 1.26 s), old town 0.41 s; within noise. Validator 0 errors.
- Deferred to later milestones: cornices and corner margins, lit-window emissive atlas, chimneys
  and dormers (would be invented detail unless `roof:levels`/dormer tags exist; they are rare),
  lifting the flat rule for large courtyard blocks, glass curtain walls by `building:material=glass`.
