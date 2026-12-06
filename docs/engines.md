# Importing Terramesh output into engines

Every export has `level.glb`, `manifest.json`, `instances.json`, `CREDITS.txt`,
`IMPORT.txt` (the notes below with the actual sizes and heights) and
`terrain/` with heightmaps, splatmaps and `terrain.json`.
Choose the target with `--profile godot|unity|unreal|blender` (default `godot`).

| Profile | Collision in `level.glb` | Terrain files |
|---|---|---|
| `godot` | `terrain-col` (static trimesh), `buildings-colonly` (convex parts) | `height.exr` (metres), `height.r16`, splats |
| `unity` | `<chunk>_collision` meshes (convex parts) | `height.r16` at `2^n + 1`, splats as alphamaps |
| `unreal` | `UCX_<chunk>_buildings_NN` convex parts | `height.png` 16-bit at Landscape sizes, splats, Z scale |
| `blender` | none | `height.exr` (metres) |

Splatmaps: `splat_0.png` RGBA = grass and meadow, forest floor, rock, paved;
`splat_1.png` RGBA = farmland, sand, water, scrub and wetland. Row 0 is north
in all images.

## Trees and props (instancing)

With `--instancing on` every tree, bush, lamp, bench and waste basket model is
written once per file and placed by `EXT_mesh_gpu_instancing` transforms (one
node per model and chunk, under the chunk's `vegetation` node). This makes a
rural level about 3x smaller and its export faster (ADR 0013). The extension
is marked optional: an importer without it shows a single copy per node, so
`--instancing auto` (the default) turns it on only where the importer reads it:

| Engine | Reads the extension | Default |
|---|---|---|
| Godot 4.7 | through the Terramesh plugin (`instancing.gd` builds `MultiMeshInstance3D`); natively from Godot 4.9 (PR #112866) | off; the plugin passes `on` |
| Blender | yes | on |
| Unity (glTFast 6.x) | yes | on |
| Unreal 5 | no evidence | off |

`instances.json` lists the same instances for engines that place their own models: per kind
`[x, y, z, yaw, scale, crown]` in glTF axes; `crown` is an extra horizontal scale (x and z) so the
crown is as wide as measured (1 = the model's own proportions). In glTF the instances carry the
same non-uniform scale.

## Large areas (tiles)

Levels above 576 chunks are written as `tiles/tile_X_Y.glb` (16 x 16 chunks
each) instead of one `level.glb`; `manifest.json` lists each file with its
chunks under `files.tiles`. Every tile keeps the same node layout and chunk
origins, so placing all tiles at the origin gives the whole level. Load or
stream them by distance in the engine. `--tile-chunks N` sets the tile size,
`--tile-chunks 0` forces one file.

## Godot 4

Copy `level.glb` into the project. The editor importer turns the `-col`
suffix into a `StaticBody3D` with a trimesh shape and `-colonly` into a
collision shape without a mesh. This is checked in CI: every fixture is
imported headless and must produce collision shapes
(`tools/import_check/check.sh`). Loading the GLB at runtime with
`GLTFDocument` does not process the suffixes. Levels generated with
`--instancing on` need the plugin enabled (or its `instancing.gd` registered
with `GLTFDocument.register_gltf_document_extension`). For Terrain3D use
`terrain/height.exr`.

## Blender

File > Import > glTF 2.0. Checked in CI by `tools/import_check/blender_check.py`
(GLB and EXR).

## Unity

Import `level.glb` with glTFast. Add a `MeshCollider` to the
`<chunk>_collision` nodes and switch off their renderers. For Unity Terrain
import `terrain/height.r16` (16 bit, byte order Windows) with the size and
height range from `IMPORT.txt`. Not yet verified by us in Unity (M9).

## Unreal Engine 5

Import `level.glb` with **Import** (not *Import Into Level*). The `UCX_`
nodes follow the FBX convention for convex collision of the mesh with the
same name. Whether Interchange's glTF path attaches them is not reliable:
forum reports say custom collision is dropped with *Import Into Level* and
in packaged builds, and Epic tracks a difference between the legacy and the
Interchange handling of `UCX_` (UE-239476). If the convex parts do not attach,
delete the `UCX_` actors and set *Collision Complexity* to *Use Complex
Collision As Simple* on the building meshes. For Landscape import
`terrain/height.png` with the X, Y, Z scale printed in `IMPORT.txt`
(Z = height range in metres x 100 / 512). Not yet verified by us in Unreal (M9).

Sources for the Unreal notes:
- https://forums.unrealengine.com/t/collisions-not-imported-with-glb-gltf-using-import-into-level/2747472
- https://forums.unrealengine.com/t/problem-to-import-custom-collision-in-gltf-format/1235328
- https://issues.unrealengine.com/issue/UE-239476
- https://forums.unrealengine.com/t/interchange-plugin-no-collision-on-packed-gltf-static-meshes/2386378
