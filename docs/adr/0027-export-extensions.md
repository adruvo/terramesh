# 0027 - No meshopt compression or LOD extensions in the export (for now)

Date: 2026-12-06. Status: accepted.

## Context

Plan M26 listed `EXT_meshopt_compression` (opt-in per profile) and LOD siblings for large
levels.

## Findings

- Godot 4's glTF importer has no `EXT_meshopt_compression` decoder (compressed files need a
  plugin; the forum reports the same for Draco). Blender's bundled importer does not read it
  either; the only add-on found is GPL v3. Unity's glTFast needs the extra
  `com.unity.meshopt.decompress` package. Only web viewers (three.js, Babylon.js) read it out of
  the box.
- `MSFT_lod` is read by Babylon.js only. Godot already generates mesh LODs on import, Unreal has
  Nanite and its own LOD tools, Unity users add LOD groups in the editor.
- Levels are already split into chunks (ADR 0003), so engines cull them per chunk.

## Decision

Neither extension is written. A file that the two verified engines (Godot, Blender) cannot open
would be a regression, and an opt-in that no supported profile can use only adds code. Revisit
when Godot or Blender gains a meshopt decoder, or when a web profile is added.
