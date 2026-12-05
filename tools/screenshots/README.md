# Screenshot tools

Scripted screenshots of a generated GLB for `docs/screenshots/`. Both tools frame the
combined bounding box of all meshes from the south-east (bearing 135, 40 degrees down,
50 degree horizontal FOV), light it with a sun from the south-west and show `COLOR_0`
vertex colours as albedo. Orientation assumes glTF Y-up with -Z = north, +X = east.

## Blender (EEVEE)

```sh
"E:/Blender Foundation/Blender 5.2/blender.exe" -b --factory-startup \
  --python tools/screenshots/blender_shot.py -- in.glb docs/screenshots/x-blender.png \
  [--width 1600 --height 900 --samples 16 --pitch 40 --yaw 135 --fov 50]
```

About 4 s for a 2 km test level (the very first run after a driver or Blender update
can take ~30 s for shader compilation).

## Godot 4 (Forward+)

```sh
tools/screenshots/godot_shot.sh in.glb docs/screenshots/x-godot.png [width height [pitch yaw]]
```

Loads the GLB at runtime with `GLTFDocument` (no editor import step, no copy of the file),
renders into an offscreen `SubViewport` of the requested size and quits. It runs windowed
because `--headless` cannot render, so a small window flashes for a few seconds.
Set `GODOT=/path/to/godot.exe` to use another binary. The project lives in `godot/`;
its `.godot/` cache is created on first run and is gitignored.

Note: Godot's glTF loader does not switch on `vertex_color_use_as_albedo` by itself (not
even for meshes without a material), so the script patches every surface that has
`COLOR_0`. A level imported into a real Godot game needs the same (import script or
material override), otherwise it renders white.

## Test level

```sh
"E:/Blender Foundation/Blender 5.2/blender.exe" -b --factory-startup \
  --python tools/screenshots/make_test_glb.py -- E:/terramesh-work/tmp/test-level.glb [--no-materials]
```

Builds a 2 km terrain with ~110 m hills, green/brown vertex colours and four boxes.
