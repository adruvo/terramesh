# Changelog

All notable changes. The format follows [Keep a Changelog](https://keepachangelog.com/), versions
follow [Semantic Versioning](https://semver.org/).

## [1.0.0] - unreleased

First release.

### Command line
- `terramesh generate`: terrain, roads with junctions and bridges, buildings with roofs and
  facades, water, vegetation and props from OpenStreetMap and Copernicus GLO-30 for any bbox.
- Engine profiles for Godot 4, Unity, Unreal Engine 5 and Blender (collision naming, terrain files).
- Chunked output, GLB tiles for large areas (`--tile-chunks`), 100 km² in about 15 s on a desktop.
- Cache of downloads and parsed extracts; `terramesh cache info|clear`; `terramesh inspect` to GeoJSON.
- `--progress` JSON events, `--benchmark`, deterministic output on every OS and thread count.

### Desktop app
- Map with place search, area presets, engine and quality settings, style defaults,
  stage progress, 3D preview of the result, recent areas.

### Godot plugin
- Editor dock: search a place, generate into `res://terramesh/<name>/`, scene with collisions,
  camera, sun and sky opened automatically.

### Packages
- Windows installer and portable zip, Linux AppImage and .deb, macOS universal .dmg, Godot plugin zip.
