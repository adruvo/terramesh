# ADR 0011 - Godot plugin in GDScript, packaging with the CLI as a sidecar

Status: accepted (2026-12-05)

## Context

M10 asks for a Godot editor dock that generates a level straight into the project, and for
installable packages on Windows, Linux and macOS. The plan named the plugin `tm-godot` and left
open whether it links the Rust code (gdext) or runs the command line.

## Decision

- The plugin is plain GDScript in `examples/godot/addons/terramesh/`. It runs the `terramesh`
  command line with `--progress` through `OS.execute_with_pipe` on a worker thread and reads the
  JSON progress lines, the same contract the desktop app uses (ADR 0010).
- The CLI is found in the editor setting `terramesh/cli_path`, then `TERRAMESH_BIN`, then PATH.
- After generation the dock waits for the editor to import every GLB and texture, reimports the
  GLBs once so their materials pick up the textures, and writes `<name>.tscn` with the level (or
  all tiles), a camera framing it, a sun and a sky. Collisions come from the `-colonly` / `-col`
  nodes the Godot profile already writes.
- No MultiMesh trees: vegetation is already merged per chunk and material in the GLB (M6), which
  draws in fewer calls than a MultiMesh per species and needs no extra import step.
- Packages: `release.yml` builds the CLI first, copies it into `crates/tm-gui/binaries/` under the
  target triple and runs `tauri build` with it as an `externalBin`, so the installers carry both.
  macOS builds both architectures and joins them with `lipo` (universal). Portable archives hold
  the CLI (and on Windows the app). Every run creates a draft release; publishing is manual.
- Packages are unsigned (no paid certificates); docs/install.md explains the first-run steps.

## Consequences

- One binary contract (CLI + `--progress`) for the app, the plugin and scripts; no Godot version
  coupling to a Rust extension ABI, and the plugin works on every platform Godot runs on.
- The plugin needs the CLI installed; the release ships it next to the app and as an archive.
- Unsigned packages show a SmartScreen / Gatekeeper warning on first start.
