# ADR 0012 - Realism pass 1: PBR textures, daylight, palettes, tree shapes

Status: accepted (2026-12-05)

## Context

After 1.0 the owner asked for levels that look as realistic as possible. Close-ups showed flat
128 px colour-only textures (black windows, flat roofs), a linear-tonemapped blue-ish light that
turned grey roofs lavender, near-white plazas, paving stones about 1 m wide and diamond-shaped trees.

## Decision

- Procedural textures become PBR sets at 256 px: albedo, a tangent-space normal map from a height
  field and a glTF metallic-roughness map (ADR 0004, point 5). They are built in parallel per kind
  on a side thread and cached, so export time does not grow. No tangents are written: engines
  generate MikkTSpace tangents (validator warning `MESH_PRIMITIVE_GENERATED_TANGENT_SPACE`).
- Road surfaces other than lane markings use 4 m square tiles (across and along, junctions too);
  lane textures keep one lane by 8 m for the dash pattern. Paving stones are 25 cm, sidewalk slabs 50 cm.
- Glass albedo is a dark blue-grey instead of near black.
- Palettes: Central European plaster tones, terracotta / dark red / anthracite / brown tiles,
  darker flat roofs (bitumen), duller paved and urban ground.
- Trees keep the 1.0 budget of 18 triangles: broadleaf crown as two cones with one colour and
  smooth normals in three silhouettes; spruce with three four-sided tiers; bushes 10 triangles.
  A 26-triangle version was measured first: export on the rural fixture went from 0.64 s to 0.94 s
  and the GLB from 179 to 240 MB (129,000 trees), so it was rejected.
- Daylight for the Godot plugin scene and the screenshot tool: warm sun at 35 degrees with blended
  shadow splits, AgX tonemapping, SSAO, SSIL, light glow, aerial-perspective fog.

## Consequences

- Rural fixture: total about 1.14 s (1.11-1.21 s at v1.0.0), GLB 191 MB (+7 %).
- Peak memory on the rural fixture rose from 538 MB to 727 MB and comes from the tree change (old
  trees with everything else new: 553 MB). Not explained yet; to investigate in the next plan.
- Screenshots: `docs/screenshots/r1-old-town-before.jpg`, `r1-old-town-after.jpg`, `r1-street-after.jpg`.
