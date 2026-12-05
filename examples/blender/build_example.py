# Builds examples/blender/old-town.blend from a Terramesh export: imports the level (or all
# tiles), adds a sun, a sky and a camera framing the area, and saves the file.
#
#   terramesh generate --bbox 17.100,48.138,17.118,48.150 --osm fixtures/old-town.osm.pbf \
#       --dem fixtures/old-town.dem.tif --profile blender --out out/old-town-blender
#   blender -b --factory-startup --python examples/blender/build_example.py -- out/old-town-blender old-town.blend
import glob
import math
import os
import sys

import bpy
from mathutils import Vector

src, dst = sys.argv[sys.argv.index("--") + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

files = sorted(glob.glob(os.path.join(src, "tiles", "*.glb"))) or [os.path.join(src, "level.glb")]
for f in files:
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(f))

# Vertex colours (COLOR_0) carry the albedo of roads, roofs and walls.
for mat in bpy.data.materials:
    if not mat.use_nodes:
        continue
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    bsdf = nodes.get("Principled BSDF")
    if bsdf and not bsdf.inputs["Base Color"].is_linked:
        attr = nodes.new("ShaderNodeVertexColor")
        attr.layer_name = "Color"
        links.new(attr.outputs["Color"], bsdf.inputs["Base Color"])

meshes = [o for o in scene.objects if o.type == "MESH"]
lo = Vector((math.inf,) * 3)
hi = Vector((-math.inf,) * 3)
for o in meshes:
    for c in o.bound_box:
        w = o.matrix_world @ Vector(c)
        lo = Vector(map(min, lo, w))
        hi = Vector(map(max, hi, w))
centre = (lo + hi) / 2
extent = max(hi.x - lo.x, hi.y - lo.y)

sun = bpy.data.objects.new("Sun", bpy.data.lights.new("Sun", "SUN"))
sun.data.energy = 4.0
sun.data.angle = math.radians(2)
sun.rotation_euler = (math.radians(50), 0, math.radians(-35))
scene.collection.objects.link(sun)

world = bpy.data.worlds.new("Sky")
world.use_nodes = True
sky = world.node_tree.nodes.new("ShaderNodeTexSky")
world.node_tree.links.new(sky.outputs["Color"], world.node_tree.nodes["Background"].inputs["Color"])
world.node_tree.nodes["Background"].inputs["Strength"].default_value = 0.3
scene.world = world

cam = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
cam.data.clip_end = extent * 6
cam.location = centre + Vector((extent * 0.6, -extent * 0.75, extent * 0.7))
cam.rotation_euler = (centre - cam.location).to_track_quat("-Z", "Y").to_euler()
scene.collection.objects.link(cam)
scene.camera = cam
scene.render.resolution_x, scene.render.resolution_y = 1600, 900
scene.render.engine = "BLENDER_EEVEE_NEXT" if "BLENDER_EEVEE_NEXT" in [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items] else "BLENDER_EEVEE"

bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(dst), compress=True)
print(f"saved {dst}: {len(meshes)} meshes from {len(files)} file(s)")
