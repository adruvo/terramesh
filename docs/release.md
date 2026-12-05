# Release checklist

1. `main` is green in CI (tests on three OSes, determinism, licences, Godot and Blender import).
2. Versions: `version` in `Cargo.toml` (workspace) and `crates/tm-gui/Cargo.toml`, `crates/tm-gui/tauri.conf.json`,
   `examples/godot/addons/terramesh/plugin.cfg`. Move the CHANGELOG section from "unreleased" to the date.
3. Benchmarks: `bench.yml` shows no regression over 10 % against the previous release (or it is explained).
4. Tag and push: `git tag v1.0.0 && git push origin v1.0.0`. `release.yml` builds the packages and
   creates a **draft** release with all files.
5. Run `install-test.yml` with the tag: on fresh Windows, Linux and macOS runners it installs the package,
   starts the app, generates a level through the Godot plugin's runner and fails above 5 minutes.
   Then smoke test the draft on a clean machine per OS ([install.md](install.md)): install, start the app,
   generate the "City block" preset, open the 3D preview; then the Godot plugin zip in an empty project.
   Target: from download to a level in Godot within 5 minutes.
6. Write the release notes from the CHANGELOG, attach screenshots, publish the draft.
