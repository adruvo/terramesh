# ADR 0019 - Bundled CC0 photo materials

Status: accepted (2026-12-05), milestone M17 of [plan-realism.md](../plan-realism.md)

## Context

All surfaces used 256 px procedural textures. They tile well and cost nothing, but roofs, paving
and asphalt look synthetic close up. The plan allows bundled assets under CC0 only.

## Decision

1. Seven ambientCG materials (CC0 1.0) are bundled:
   - Asphalt033 for asphalt and lanes, with lane dashes painted in;
   - PavingStones150 for old-town setts and PavingStones119 for sidewalks;
   - Gravel043, Concrete049;
   - RoofingTiles014A for tiles and RoofingTiles001 for slate.
2. `tools/assets/build_cc0.py` prepares them once and the 1024 px JPEGs are committed:
   - each texture repeats a whole number of times so it fits the mesh's metric UVs without
     seams; the real size stays within about +-40 %;
   - roof albedos are made neutral grey so `roof:colour` and the regional colours still tint them;
   - the roughness map becomes a glTF metallic-roughness map.
   The set is 5.8 MB.
3. Export embeds the JPEG bytes as they are (`image/jpeg` in core glTF, no extension), so there
   is no decode or encode at generation time and no new dependency. KTX2/Basis was planned, but
   it needs an encoder tool in the build and support varies by engine; JPEG works in every
   engine and in the web preview.
4. `--textures cc0` is the default. `--textures procedural` keeps 1.0's look. Facades, flat and
   metal roofs, rails, zebras and water stay procedural: their layout (windows, seams, bars) is
   generated per building.

## Consequences

- Roofs show real tile relief and colour variation; setts and asphalt read as photographs.
- Speed unchanged (rural 1.08-1.19 s, old town 0.42 s). The GLB grows by the textures used
  (old town +3.4 MB). The binary grows by 5.8 MB.
- Deferred: `--compress meshopt|draco` and LOD siblings. Neither is supported in stock Godot,
  and instancing already removed most of the size (ADR 0013). CC0 tree models: the
  canopy-measured trees use our low-poly models.
