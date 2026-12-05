# Renders a camera orbit of a .blend made by examples/blender/build_example.py into PNG frames:
#   blender -b old-town.blend --python tools/screenshots/orbit_gif.py -- <frames_dir> [frames]
# then join them into a GIF (tools/screenshots/README.md).
import math
import os
import sys

import bpy
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1:]
out, n = args[0], int(args[1]) if len(args) > 1 else 36
scene = bpy.context.scene
cam = scene.camera
meshes = [o for o in scene.objects if o.type == "MESH"]
pts = [o.matrix_world @ Vector(c) for o in meshes for c in o.bound_box]
centre = sum(pts, Vector()) / len(pts)
extent = max(max(p.x for p in pts) - min(p.x for p in pts), max(p.y for p in pts) - min(p.y for p in pts))
scene.render.resolution_x, scene.render.resolution_y = 720, 405
scene.eevee.taa_render_samples = 8
for i in range(n):
    a = 2 * math.pi * i / n
    cam.location = centre + Vector((math.cos(a) * extent * 0.8, math.sin(a) * extent * 0.8, extent * 0.55))
    cam.rotation_euler = (centre - cam.location).to_track_quat("-Z", "Y").to_euler()
    scene.render.filepath = os.path.join(out, f"f{i:03}.png")
    bpy.ops.render.render(write_still=True)
