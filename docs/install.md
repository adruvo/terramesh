# Install

Download from the [releases page](https://github.com/adruvo/terramesh/releases). Every package holds
the desktop app and the `terramesh` command line.

| System | File | Notes |
|---|---|---|
| Windows 10/11 | `Terramesh_x.y.z_x64-setup.exe` or `.msi` | SmartScreen: "More info" then "Run anyway" (the installer is not signed). Portable: `terramesh-x.y.z-x86_64-pc-windows-msvc-portable.zip` |
| Linux | `.AppImage` (any distro) or `.deb` (Debian, Ubuntu) | AppImage: `chmod +x` then run. CLI only: the `.tar.gz` |
| macOS 11+ (Intel and Apple Silicon) | `Terramesh_x.y.z_universal.dmg` | Not notarised: drag to Applications, then right-click the app, "Open", "Open". Or `xattr -dr com.apple.quarantine /Applications/Terramesh.app` |

The packages are unsigned because code-signing certificates cost money; the source and the CI build
logs are public, so you can check or build them yourself (`cargo build --release`).

## Godot plugin

1. Unzip `terramesh-godot-plugin-x.y.z.zip` into your project so you get `addons/terramesh/`.
2. Project > Project Settings > Plugins: enable Terramesh. A "Terramesh" dock tab appears next to Scene and Import.
3. If the CLI is not on PATH, set Editor Settings > `terramesh/cli_path` to the `terramesh` binary
   (in the app's install folder, or from the portable archive), or set `TERRAMESH_BIN`.
4. Search a place, pick the size, Generate. The level opens as `res://terramesh/<name>/<name>.tscn`.

The example project in `examples/godot/` has the plugin enabled already.

## Command line only

Unpack the archive for your system and put `terramesh` on PATH; see [cli.md](cli.md).
