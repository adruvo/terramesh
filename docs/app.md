# Desktop app

`terramesh-app` picks an area on a map, generates the level with the
`terramesh` command line and shows it in 3D.

1. **Pick an area.** Search a place or click the map to move the square;
   presets set the size (city block 0.6 km, district 2 km, town 5 km,
   landscape 10 km), the slider goes up to 20 km. The panel shows the area
   and a time estimate. Areas above about 38 km² are written as tiles.
2. **Settings.** Engine profile (Godot, Unity, Unreal, Blender), quality and
   the output folder. *Style defaults* sets the values used where
   OpenStreetMap has no tags (storey height, storeys, roof rules); the full
   style file can be edited too and is saved with the output.
3. **Generate.** Progress per stage, Cancel, a log, and a summary with the
   triangle counts and skipped features. *Open folder* and *3D preview*
   follow. Recent areas are listed at the bottom.

The first area in a country downloads its OpenStreetMap extract from
Geofabrik and the elevation tiles once; later runs use the cache.

Build from source: `cargo build --release -p terramesh -p tm-gui`, then run
`target/release/terramesh-app`. On Linux install WebKitGTK first
(`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev`).
