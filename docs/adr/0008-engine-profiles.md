# 0008 - Engine profiles, collisions and terrain files

Date: 2026-12-05. Status: accepted.

## Decisions

1. `--profile godot|unity|unreal|blender` changes only node names,
   collision geometry and the files in `terrain/`; the visual meshes are the
   same for all profiles (one code path, one benchmark).
2. **Collisions.** Terrain: Godot `-col` trimesh; other engines build their
   own from the terrain mesh or Landscape. Buildings: one oriented box per
   mass (minimum rotated rectangle, ground - 0.3 m to the roof top) instead
   of convex hulls: cheap, always convex and good enough for walls. Godot
   `-colonly` merged per chunk, Unity a `<chunk>_collision` mesh, Unreal
   `UCX_` per box, Blender none.
3. **Unreal `UCX_` question (plan M7):** glTF through Interchange does not
   reliably attach `UCX_` collision (see `docs/engines.md` for the sources).
   We still write `UCX_` nodes because the regular Import path is reported
   to work, and document *Use Complex Collision As Simple* as the fallback.
   To be confirmed in Unreal in M9.
4. **Terrain files** written without new dependencies: R16 little-endian,
   16-bit PNG (the `png` crate we already use) and a minimal uncompressed
   single-channel float OpenEXR writer (about 60 lines, verified by
   Blender loading it). Sizes: `2^n + 1` for Godot and Unity, the Unreal
   Landscape sizes (127 to 8129) for Unreal, the native 2 m grid for
   Blender. The square covers the whole level from its south-west corner;
   metadata (extent, metres per pixel, height range, Unreal scale) goes to
   `terrain/terrain.json` and `IMPORT.txt`.
5. **Splatmaps** are two RGBA PNGs with 8 ground classes, each pixel the
   share of the 4 ground samples around it.
6. **Import smoke tests in CI** (`.github/workflows/import.yml`): all three
   fixtures, profiles `godot` and `blender`; Godot runs the editor import
   headless (so suffixes are processed) and must report meshes and
   collision shapes; Blender must import meshes and the EXR.

## Deferred

- Optional meshopt compression, quantisation and far-terrain LODs: moved to
  M8 (speed and size), measured there.
- `EXT_mesh_gpu_instancing` for Unity and Blender: moved to M8 with the
  instancing measurements; `instances.json` covers all engines now.
- Manual Unity and Unreal imports with screenshots: M9 (needs the engines
  installed with an account, which this machine does not have).

## Benchmark (25 km2 Bratislava, 2026-12-05)

Same machine, M4 binary and this one run alternately: M4 9.2 to 11.3 s, now
9.7 to 10.2 s, although levels now also hold water, 89k vegetation instances
(1.6 M triangles), roofs and terrain files. Paid for by parallel banded road
conforming, ring search in the water surface index, indexed vegetation models
with shared vertices, parallel resampling and splatmaps, fast PNG compression
and writing the terrain files alongside the GLB. Parse time varies by
1 s between runs (disk cache). Peak memory rose from 0.9 to 1.36 GB (more
geometry); to be reduced in M8.
