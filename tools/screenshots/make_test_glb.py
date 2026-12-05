# Builds a synthetic test level GLB (2 km terrain with hills, vertex colours, a few boxes)
# for checking the screenshot tools without a real Terramesh export.
# Usage: blender.exe -b --factory-startup --python tools/screenshots/make_test_glb.py -- <out.glb> [--no-materials]
import math
import sys

import bmesh
import bpy

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
out = argv[0] if argv else "test-level.glb"
NO_MATERIALS = "--no-materials" in argv  # bare meshes with COLOR_0 only

bpy.ops.wm.read_factory_settings(use_empty=True)

SIZE = 2000.0
N = 128


def height(x, y):
    h = 0.0
    for cx, cy, r, a in ((300, 200, 450, 110), (-500, -300, 380, 80), (-200, 600, 300, 60), (600, -600, 350, 95)):
        d2 = ((x - cx) ** 2 + (y - cy) ** 2) / (r * r)
        h += a * math.exp(-d2)
    h += 6.0 * math.sin(x / 70.0) * math.cos(y / 90.0)
    return h


def colour(h, slope):
    t = max(0.0, min(1.0, h / 110.0))
    green = (0.18, 0.42, 0.12)
    brown = (0.45, 0.32, 0.18)
    rock = (0.55, 0.52, 0.48)
    c = [g + (b - g) * t for g, b in zip(green, brown)]
    s = max(0.0, min(1.0, (slope - 0.25) * 2.0))
    return [ci + (r - ci) * s for ci, r in zip(c, rock)] + [1.0]


mesh = bpy.data.meshes.new("terrain")
bm = bmesh.new()
verts = []
for j in range(N + 1):
    for i in range(N + 1):
        x = -SIZE / 2 + SIZE * i / N
        y = -SIZE / 2 + SIZE * j / N
        verts.append(bm.verts.new((x, y, height(x, y))))
for j in range(N):
    for i in range(N):
        a = j * (N + 1) + i
        bm.faces.new((verts[a], verts[a + 1], verts[a + N + 2], verts[a + N + 1]))
bm.to_mesh(mesh)
bm.free()

attr = mesh.color_attributes.new("Col", "FLOAT_COLOR", "POINT")
step = SIZE / N
for v in mesh.vertices:
    x, y, z = v.co
    dx = (height(x + step, y) - height(x - step, y)) / (2 * step)
    dy = (height(x, y + step) - height(x, y - step)) / (2 * step)
    attr.data[v.index].color = colour(z, math.hypot(dx, dy))
mesh.color_attributes.active_color = attr


def vc_material(name):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    ca = nt.nodes.new("ShaderNodeVertexColor")
    ca.layer_name = "Col"
    nt.links.new(ca.outputs["Color"], bsdf.inputs["Base Color"])
    bsdf.inputs["Roughness"].default_value = 0.9
    return mat


terrain = bpy.data.objects.new("terrain", mesh)
bpy.context.scene.collection.objects.link(terrain)
if not NO_MATERIALS:
    mesh.materials.append(vc_material("terrain_mat"))
for p in mesh.polygons:
    p.use_smooth = True

# A few "buildings" with flat vertex colours.
for k, (x, y, w, d, hgt, col) in enumerate((
    (-100, -100, 40, 60, 25, (0.8, 0.75, 0.7)),
    (-40, -120, 30, 30, 40, (0.7, 0.3, 0.25)),
    (-160, -40, 50, 25, 15, (0.85, 0.85, 0.8)),
    (50, -250, 35, 35, 60, (0.4, 0.4, 0.45)),
)):
    base = height(x, y)
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co.x = x + v.co.x * w
        v.co.y = y + v.co.y * d
        v.co.z = base - 5 + (v.co.z + 0.5) * (hgt + 5)
    m = bpy.data.meshes.new(f"box{k}")
    bm.to_mesh(m)
    bm.free()
    ca = m.color_attributes.new("Col", "FLOAT_COLOR", "POINT")
    for c in ca.data:
        c.color = (*col, 1.0)
    if not NO_MATERIALS:
        m.materials.append(vc_material(f"box_mat{k}"))
    o = bpy.data.objects.new(f"box{k}", m)
    bpy.context.scene.collection.objects.link(o)

kw = dict(filepath=out, export_format="GLB", export_yup=True, export_apply=True)
try:
    bpy.ops.export_scene.gltf(**kw, export_vertex_color="ACTIVE")
except TypeError:
    bpy.ops.export_scene.gltf(**kw, export_colors=True)
print("wrote", out)
