# ADR 0013 - Trees and props as GPU instances

Status: accepted (2026-12-05), milestone M11 of [plan-realism.md](../plan-realism.md)

## Context

1.0 merged every tree and prop into one mesh per chunk. The rural fixture has about 129,000
trees: they were most of its 191 MB GLB, most of the export time, and the peak memory (727 MB
after the 1.1 tree shapes, 538 MB at 1.0). More detailed trees (planned for M13 and M17) would
multiply all three.

## Decision

1. `--instancing auto|on|off`. When on, each model (kind and variant, 18 at most) is written once
   per GLB, and each chunk gets one node per model with `EXT_mesh_gpu_instancing` TRANSLATION,
   ROTATION (yaw quaternion around +Y) and SCALE accessors. The extension is in `extensionsUsed`,
   not `extensionsRequired`, so other loaders still open the file.
2. `auto` is on for the `unity` (glTFast) and `blender` profiles, whose importers read the extension,
   and off for `godot` and `unreal`: stock Godot 4.7 ignores it (support is a draft for 4.9,
   godot PR #112866) and for Unreal there is no evidence of support.
3. The Godot plugin registers `instancing.gd`, a `GLTFDocumentExtension` that builds a
   `MultiMeshInstance3D` per instanced node, and generates with `--instancing on`. The screenshot
   tool registers the same script. CI checks that the plugin scene has MultiMeshes.
4. Merged mode keeps working and now reserves exact capacities: vegetation meshes per chunk and the
   GLB binary buffer are sized up front, so they are not reallocated (and held twice) while growing.
5. The desktop preview keeps three.js `InstancedMesh` objects instead of merging them.

A unit test checks that instance transforms reproduce the merged mesh vertex by vertex.

## Consequences

Rural fixture (13 km2), one run each after warm-up:

| Mode | Export | Total | Peak memory | GLB |
|---|---|---|---|---|
| 1.0 | 0.57-0.65 s | 1.11-1.21 s | 538 MB | 179 MB |
| merged, before this ADR | 0.61-0.64 s | 1.03-1.06 s | 727 MB | 191 MB |
| merged, with reserved buffers | 0.47 s | 0.91 s | 544 MB | 191 MB |
| instanced | 0.33-0.37 s | 0.69-0.80 s | 293 MB | 62 MB |

Godot screenshots of the old-town fixture are identical in both modes (mean pixel difference 0.002).
Unity and Unreal remain unverified until M18.
