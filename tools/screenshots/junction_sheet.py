"""Render top-down views of random road junctions into one contact sheet.

Usage:
  blender -b --factory-startup --python tools/screenshots/junction_sheet.py -- \
      <level.glb> <junctions.json> <out_dir> [--count 50] [--size 40] [--seed 1]

`junctions.json` comes from `terramesh generate --debug`. Each view is an
orthographic top-down render of `size` metres around one junction; the tiles
are written as PNGs and a sheet.png that numbers them for review.
"""
import json
import math
import random
import sys

import bpy
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
glb, jpath, out = argv[0], argv[1], argv[2]
opts = dict(zip(argv[3::2], argv[4::2]))
count = int(opts.get("--count", 50))
size = float(opts.get("--size", 40))
seed = int(opts.get("--seed", 1))

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=glb)
scene = bpy.context.scene
scene.render.engine = "BLENDER_EEVEE_NEXT" if "BLENDER_EEVEE_NEXT" in [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items] else "BLENDER_EEVEE"
scene.render.resolution_x = 320
scene.render.resolution_y = 320
scene.view_settings.view_transform = "Standard"
world = bpy.data.worlds.new("w")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[1].default_value = 1.2
scene.world = world
sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
sun.data.energy = 3.0
sun.rotation_euler = (math.radians(30), 0, math.radians(30))
scene.collection.objects.link(sun)
cam_data = bpy.data.cameras.new("cam")
cam_data.type = "ORTHO"
cam_data.ortho_scale = size
cam_data.clip_end = 5000
cam = bpy.data.objects.new("cam", cam_data)
scene.collection.objects.link(cam)
scene.camera = cam

junctions = json.load(open(jpath))
random.Random(seed).shuffle(junctions)
picked = junctions[:count]
# glTF -> Blender: local (x east, y north) stays (x, y); height is z.
for i, j in enumerate(picked):
    cam.location = Vector((j["x"], j["y"], 2000))
    cam.rotation_euler = (0, 0, 0)
    scene.render.filepath = f"{out}/junction_{i:02d}.png"
    bpy.ops.render.render(write_still=True)
json.dump(picked, open(f"{out}/picked.json", "w"))
