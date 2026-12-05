# Blender example

`build_example.py` turns a Terramesh export into a ready `.blend`: the level (or all tiles),
vertex colours as albedo, a sun, a sky and a camera. From the repository root:

```
terramesh generate --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf \
    --dem fixtures/old-town.dem.tif --profile blender --out out/old-town-blender
blender -b --factory-startup --python examples/blender/build_example.py -- out/old-town-blender old-town.blend
```

The `.blend` (about 20 MB) is not stored in git; CI builds it in `import.yml`.

![Old town, Blender](../../docs/screenshots/m10-blender-example.jpg)
