# Godot example and plugin

Open this folder in Godot 4.4 or newer. The Terramesh plugin (`addons/terramesh/`) is enabled; its
dock tab sits next to Scene and Import. Search a place, choose the size and quality, Generate. The
level is written to `res://terramesh/<name>/` and `<name>.tscn` opens with collisions, a camera,
a sun and a sky. The plugin needs the `terramesh` CLI: Editor Settings > `terramesh/cli_path`,
`TERRAMESH_BIN` or PATH. Generated levels are ignored by git.

To use the plugin in your own project copy `addons/terramesh/` and enable it in Project Settings > Plugins.

![Generated scene](../../docs/screenshots/m10-godot-plugin-scene.jpg)
