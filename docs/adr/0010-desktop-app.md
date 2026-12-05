# 0010 - Desktop app: Tauri 2, the CLI as a child process

Date: 2026-12-05. Status: accepted.

## Decision

The desktop app (`crates/tm-gui`, binary `terramesh-app`) is built with
**Tauri 2**, MapLibre GL JS (BSD-3-Clause) for the map and three.js (MIT)
for the 3D preview. The owner chose Tauri over Bevy on 2026-12-05 because
Tauri and its web UI stack are far more widely used, which matters for
contributors and for building forms, maps and search quickly. Bevy was
therefore not prototyped further.

The plan asked for a measurement first. The Tauri preview prototype was
measured on the M8 outputs (same machine as ADR 0009, 1600 x 900):

| Level | Load | Frame (median, p95) | Draw calls |
|---|---|---|---|
| 25 km², one 330 MB GLB, as exported | 6.7 s | 47.9, 57.9 ms | 8216 |
| 100 km², 9 tiles, as exported | 15.4 s | 127.7, 142.0 ms | 19151 |
| 25 km², meshes merged per material | 6.1 s | 4.8, 6.1 ms | 541 |
| 100 km², meshes merged per material | 15.2 s | 16.2, 20.6 ms | 1813 |

Frame time is dominated by draw calls, so the preview merges every mesh
that shares a material after loading (per-chunk ground stays separate);
large levels then render at 60 fps. Tiles load nearest-first and appear as
they arrive. The app binary is 9 MB (release, Windows).

## How the app runs a generation

The app starts the `terramesh` command line (next to the app executable,
else `TERRAMESH_BIN`, else PATH) with `generate --progress`, which prints
one JSON event per stage start, stage end and tile. Cancel kills the child
process. Reasons: no generation logic in the GUI (architecture rule),
cancellation is immediate and leaves no half-finished state in the app's
memory, and a crash in generation cannot take the app down. The manifest
now also lists the skipped and repaired features (`skipped`), shown in the
app's summary.

Settings and recent areas are stored in the OS config folder
(`terramesh/gui.json`; `TERRAMESH_CONFIG_DIR` overrides). Place search uses
OpenStreetMap's Nominatim, one request per search; base map tiles come from
OpenFreeMap. Both are free services without keys.

## Consequences

- MSRV raised from 1.88 to 1.92 (Tauri 2.13). Linux CI installs WebKitGTK.
- Output of the generator is unchanged apart from the new `skipped` field
  in `manifest.json` (old-town fixture: all other files byte-identical).
- The plan's "Done when" includes a test with a person who has not seen the
  app; that needs the owner. Windows was tested by hand (map, presets,
  generate, progress, summary, preview); Linux and macOS are built in CI.
