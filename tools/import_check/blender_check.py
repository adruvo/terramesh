"""Import a Terramesh GLB (and terrain EXR if present) in Blender and check it.

blender -b --factory-startup --python tools/import_check/blender_check.py -- <out_dir>
Exit code 1 when nothing imported or the EXR does not load.
"""
import json
import os
import sys

import bpy

out = sys.argv[sys.argv.index("--") + 1]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=os.path.join(out, "level.glb"))
meshes = [o for o in bpy.data.objects if o.type == "MESH"]
tris = sum(len(o.data.polygons) for o in meshes)
res = {"mesh_objects": len(meshes), "polygons": tris}
exr = os.path.join(out, "terrain", "height.exr")
if os.path.exists(exr):
    img = bpy.data.images.load(exr)
    res["exr_size"] = list(img.size)
    px = img.pixels[:4]
    res["exr_first_pixel"] = round(px[0], 2)
print("blender_check", json.dumps(res))
ok = len(meshes) > 0 and tris > 0 and (not os.path.exists(exr) or res["exr_size"][0] > 0)
sys.exit(0 if ok else 1)
