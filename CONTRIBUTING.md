# Contributing

Thanks for helping. Bugs, data problems and ideas go into GitHub issues; please add the bbox,
the command and the `--benchmark` output, and a screenshot if the level looks wrong.

## Build and test

```
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
tools/determinism/check.sh target/release/terramesh   # output must be byte-identical
```

The desktop app needs the Tauri system libraries on Linux
(`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libxdo-dev libssl-dev`); run it with
`cargo run -p tm-gui --bin terramesh-app`. Import checks for Godot and Blender are in
`tools/import_check/`, screenshots in `tools/screenshots/`.

## Rules

- Read [docs/architecture.md](docs/architecture.md) first. Bigger decisions get an ADR in `docs/adr/`.
- Speed comes first: `--benchmark` before and after; a slowdown over 10 % needs a reason in the PR.
- Output must stay deterministic for the same input and seed, on every OS and thread count.
- Windows, Linux and macOS are equal targets; CI runs all three.
- Code is MIT OR Apache-2.0. No GPL or LGPL dependencies (`cargo deny check licenses`), assets CC0 only,
  no raw OSM data in exports. By opening a pull request you agree to license your work under both.
- Update the docs in the same pull request as the code.
