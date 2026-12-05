# Renders a GLB to a PNG with Blender EEVEE: sun with soft shadows, sky colour,
# camera from the south-east framing the whole scene, vertex colours (COLOR_0) as albedo.
#
# Usage:
#   blender.exe -b --factory-startup --python tools/screenshots/blender_shot.py -- \
#       <in.glb> <out.png> [--width 1600] [--height 900] [--samples 32] [--pitch 40] [--yaw 135]
#
# Orientation: glTF Y-up is converted to Blender Z-up on import (glTF -Z -> Blender +Y),
# so with the usual "glTF -Z is north" convention Blender +Y is north and +X is east.
import argparse
import math
import os
import sys
import time

import bpy
from mathutils import Vector

t0 = time.time()
argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
ap = argparse.ArgumentParser(prog="blender_shot.py")
ap.add_argument("input")
ap.add_argument("output")
ap.add_argument("--width", type=int, default=1600)
ap.add_argument("--height", type=int, default=900)
ap.add_argument("--samples", type=int, default=16)
ap.add_argument("--pitch", type=float, default=40.0, help="degrees below the horizon")
ap.add_argument("--yaw", type=float, default=135.0,
                help="compass bearing of the camera from the scene centre, 135 = south-east")
ap.add_argument("--fov", type=float, default=50.0, help="horizontal field of view in degrees")
ap.add_argument("--zoom", type=float, default=1.0, help="move the camera this many times closer")
ap.add_argument("--focus", default="0.5,0.5",
                help="point to look at, as fractions of the scene width (west-east) and depth (south-north)")
args = ap.parse_args(argv)

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

# --- import -----------------------------------------------------------------
# A directory means a tiled export: import every tiles/*.glb.
if os.path.isdir(args.input):
    import glob
    for f in sorted(glob.glob(os.path.join(args.input, "tiles", "*.glb"))):
        bpy.ops.import_scene.gltf(filepath=os.path.abspath(f))
else:
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(args.input))
# Collision-only nodes of the godot, unity and unreal profiles are not drawn.
for o in list(bpy.data.objects):
    if "-colonly" in o.name or "_collision" in o.name or o.name.startswith("UCX_"):
        bpy.data.objects.remove(o, do_unlink=True)
meshes = [o for o in scene.objects if o.type == "MESH"]
if not meshes:
    sys.exit("blender_shot: no meshes in " + args.input)


def ensure_vertex_colour(obj):
    """Make sure the material(s) of obj take Base Color from the first colour attribute."""
    me = obj.data
    if not me.color_attributes:
        return
    layer = me.color_attributes[0].name
    if not me.materials:
        me.materials.append(bpy.data.materials.new(obj.name + "_vc"))
    for i, mat in enumerate(me.materials):
        if mat is None:
            mat = me.materials[i] = bpy.data.materials.new(obj.name + "_vc")
        mat.use_nodes = True
        nt = mat.node_tree
        bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        sock = bsdf.inputs["Base Color"]
        # Already driven by a colour attribute somewhere upstream? Then keep it.
        stack, seen = [sock], set()
        found = False
        while stack:
            s = stack.pop()
            for link in s.links:
                n = link.from_node
                if n.type == "VERTEX_COLOR" or (n.type == "ATTRIBUTE"):
                    found = True
                if n.name not in seen:
                    seen.add(n.name)
                    stack.extend(n.inputs)
        if found:
            continue
        ca = nt.nodes.new("ShaderNodeVertexColor")
        ca.layer_name = layer
        if sock.is_linked:
            src = sock.links[0].from_socket
            mix = nt.nodes.new("ShaderNodeMix")
            mix.data_type = "RGBA"
            mix.blend_type = "MULTIPLY"
            mix.inputs["Factor"].default_value = 1.0
            nt.links.new(src, mix.inputs[6])
            nt.links.new(ca.outputs["Color"], mix.inputs[7])
            nt.links.new(mix.outputs[2], sock)
        else:
            base = tuple(sock.default_value)
            if base[:3] == (1.0, 1.0, 1.0) or base[:3] == (0.8, 0.8, 0.8):
                nt.links.new(ca.outputs["Color"], sock)
            else:
                mix = nt.nodes.new("ShaderNodeMix")
                mix.data_type = "RGBA"
                mix.blend_type = "MULTIPLY"
                mix.inputs["Factor"].default_value = 1.0
                mix.inputs[6].default_value = base
                nt.links.new(ca.outputs["Color"], mix.inputs[7])
                nt.links.new(mix.outputs[2], sock)


for o in meshes:
    ensure_vertex_colour(o)

# --- bounds -----------------------------------------------------------------
bpy.context.view_layer.update()
corners = [o.matrix_world @ Vector(c) for o in meshes for c in o.bound_box]
lo = Vector((min(c.x for c in corners), min(c.y for c in corners), min(c.z for c in corners)))
hi = Vector((max(c.x for c in corners), max(c.y for c in corners), max(c.z for c in corners)))
centre = (lo + hi) / 2
size = hi - lo
box = [Vector((x, y, z)) for x in (lo.x, hi.x) for y in (lo.y, hi.y) for z in (lo.z, hi.z)]

# --- camera -----------------------------------------------------------------
yaw = math.radians(args.yaw)
pitch = math.radians(args.pitch)
# Direction from the centre towards the camera (bearing measured clockwise from north = +Y).
to_cam = Vector((math.sin(yaw) * math.cos(pitch), math.cos(yaw) * math.cos(pitch), math.sin(pitch)))
fwd = -to_cam
right = fwd.cross(Vector((0, 0, 1))).normalized()
up = right.cross(fwd).normalized()
aspect = args.width / args.height
tan_h = math.tan(math.radians(args.fov) / 2)
tan_v = tan_h / aspect
diag = size.length
cam_data = bpy.data.cameras.new("shot_cam")
cam_data.sensor_fit = "HORIZONTAL"
cam_data.angle = math.radians(args.fov)
cam = bpy.data.objects.new("shot_cam", cam_data)
scene.collection.objects.link(cam)
cam.rotation_euler = fwd.to_track_quat("-Z", "Y").to_euler()
scene.camera = cam
scene.render.resolution_x = args.width
scene.render.resolution_y = args.height
bpy.context.view_layer.update()
# Tight fit of the bounding box corners for this view direction (handles perspective and
# off-centre framing), then back off a little for a margin.
loc, _scale = cam.camera_fit_coords(bpy.context.evaluated_depsgraph_get(), [c for p in box for c in p])
dist = (loc - centre).dot(to_cam)
cam.location = loc + to_cam * dist * 0.06
dist *= 1.06
if args.zoom != 1.0:
    fx, fy = (float(v) for v in args.focus.split(","))
    target = Vector((lo.x + fx * size.x, lo.y + fy * size.y, lo.z + size.z * 0.3))
    dist /= args.zoom
    cam.location = target + to_cam * dist
cam_data.clip_start = max(0.1, dist * 0.0005)
cam_data.clip_end = dist + diag * 2 + 1000

# --- light and world --------------------------------------------------------
sun_data = bpy.data.lights.new("sun", "SUN")
sun_data.energy = 4.5
sun_data.angle = math.radians(3.0)  # soft shadow edges
sun_data.color = (1.0, 0.96, 0.9)
if hasattr(sun_data, "use_shadow"):
    sun_data.use_shadow = True
sun = bpy.data.objects.new("sun", sun_data)
scene.collection.objects.link(sun)
# Sun from the south-west, 28 degrees high: rakes across the terrain as seen from the SE camera.
sun_dir = Vector((-math.sin(math.radians(45)), -math.cos(math.radians(45)), math.tan(math.radians(28)))).normalized()
sun.rotation_euler = (-sun_dir).to_track_quat("-Z", "Y").to_euler()

world = bpy.data.worlds.new("sky")
scene.world = world
world.use_nodes = True
wnt = world.node_tree
bg = next(n for n in wnt.nodes if n.type == "BACKGROUND")
# Vertical gradient sky (pale horizon, blue zenith) driven by the view direction.
geo = wnt.nodes.new("ShaderNodeNewGeometry")
sep = wnt.nodes.new("ShaderNodeSeparateXYZ")
ramp = wnt.nodes.new("ShaderNodeValToRGB")
ramp.color_ramp.elements[0].position = 0.0
ramp.color_ramp.elements[0].color = (0.62, 0.72, 0.85, 1)
ramp.color_ramp.elements[1].position = 0.5
ramp.color_ramp.elements[1].color = (0.18, 0.36, 0.72, 1)
wnt.links.new(geo.outputs["Incoming"], sep.inputs[0])
# Incoming points from the shading point towards the viewer, so flip Z.
neg = wnt.nodes.new("ShaderNodeMath")
neg.operation = "MULTIPLY"
neg.inputs[1].default_value = -1.0
wnt.links.new(sep.outputs["Z"], neg.inputs[0])
wnt.links.new(neg.outputs[0], ramp.inputs["Fac"])
wnt.links.new(ramp.outputs["Color"], bg.inputs["Color"])
# Dim ambient for lighting (so the sun shapes the terrain) but a brighter backdrop for the camera.
lp = wnt.nodes.new("ShaderNodeLightPath")
strength = wnt.nodes.new("ShaderNodeMapRange")
strength.inputs["To Min"].default_value = 0.35
strength.inputs["To Max"].default_value = 1.0
wnt.links.new(lp.outputs["Is Camera Ray"], strength.inputs["Value"])
wnt.links.new(strength.outputs["Result"], bg.inputs["Strength"])

# --- render settings --------------------------------------------------------
engines = {e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items}
scene.render.engine = "BLENDER_EEVEE_NEXT" if "BLENDER_EEVEE_NEXT" in engines else "BLENDER_EEVEE"
ee = scene.eevee
if hasattr(ee, "taa_render_samples"):
    ee.taa_render_samples = args.samples
for attr, val in (("use_shadows", True), ("use_raytracing", False), ("use_gtao", True),
                  ("shadow_ray_count", 2), ("shadow_step_count", 8)):
    if hasattr(ee, attr):
        setattr(ee, attr, val)
scene.render.resolution_x = args.width
scene.render.resolution_y = args.height
scene.render.resolution_percentage = 100
scene.render.film_transparent = False
# Standard keeps vertex colours close to what a game engine shows.
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "None"
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGB"
out = os.path.abspath(args.output)
os.makedirs(os.path.dirname(out), exist_ok=True)
scene.render.filepath = out
bpy.ops.render.render(write_still=True)
print("blender_shot: bounds %s..%s, camera dist %.0f m, wrote %s in %.1f s"
      % (tuple(round(v) for v in lo), tuple(round(v) for v in hi), dist, out, time.time() - t0))
