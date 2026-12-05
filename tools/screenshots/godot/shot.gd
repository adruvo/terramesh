# Loads a GLB at runtime (GLTFDocument, no editor import), lights it, frames a camera on the
# combined mesh AABB from the south-east and saves one PNG, then quits.
# User args (after "--"): <in.glb> <out.png> [width] [height] [pitch_deg] [yaw_deg]
# Godot is Y-up like glTF; -Z is north, +X is east. yaw is a compass bearing (135 = south-east).
extends Node

const FOV_H := 50.0
const WARMUP_FRAMES := 12

func _ready() -> void:
	var args := OS.get_cmdline_user_args()
	if args.size() < 2:
		_fail("usage: -- <in.glb> <out.png> [width] [height] [pitch] [yaw]")
		return
	var in_path: String = args[0]
	var out_path: String = args[1]
	var w := int(args[2]) if args.size() > 2 else 1600
	var h := int(args[3]) if args.size() > 3 else 900
	var pitch := deg_to_rad(float(args[4]) if args.size() > 4 else 40.0)
	var yaw := deg_to_rad(float(args[5]) if args.size() > 5 else 135.0)

	var doc := GLTFDocument.new()
	var state := GLTFState.new()
	var err := doc.append_from_file(in_path, state)
	if err != OK:
		_fail("cannot read %s (error %d)" % [in_path, err])
		return
	var level := doc.generate_scene(state)
	if level == null:
		_fail("glTF scene generation failed for " + in_path)
		return
	_hide_collision(level)

	# Render into an offscreen SubViewport so the output size does not depend on the window/screen.
	var vp := SubViewport.new()
	vp.size = Vector2i(w, h)
	vp.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	vp.msaa_3d = Viewport.MSAA_4X
	vp.own_world_3d = true
	add_child(vp)
	vp.add_child(level)

	var meshes: Array[MeshInstance3D] = []
	_collect_meshes(level, meshes)
	if meshes.is_empty():
		_fail("no MeshInstance3D in " + in_path)
		return
	var colour_surfaces := 0
	for mi in meshes:
		colour_surfaces += _ensure_vertex_colour(mi)

	var box := AABB()
	var first := true
	for mi in meshes:
		var b: AABB = mi.global_transform * mi.get_aabb()
		box = b if first else box.merge(b)
		first = false

	# Camera orientation.
	var to_cam := Vector3(sin(yaw) * cos(pitch), sin(pitch), -cos(yaw) * cos(pitch)).normalized()
	var fwd := -to_cam
	var right := fwd.cross(Vector3.UP).normalized()
	var up := right.cross(fwd).normalized()
	var tan_h := tan(deg_to_rad(FOV_H) / 2.0)
	var tan_v := tan_h * float(h) / float(w)

	# Tight perspective fit of the 8 box corners: solve each screen axis for the camera
	# offset and depth that touch both edges, then take the farther depth.
	var ax_r := -INF; var bx_r := INF; var ay_r := -INF; var by_r := INF
	for i in 8:
		var p := box.get_endpoint(i)
		var x := p.dot(right); var y := p.dot(up); var z := p.dot(fwd)
		ax_r = max(ax_r, x - tan_h * z); bx_r = min(bx_r, x + tan_h * z)
		ay_r = max(ay_r, y - tan_v * z); by_r = min(by_r, y + tan_v * z)
	var cx := (ax_r + bx_r) / 2.0
	var cy := (ay_r + by_r) / 2.0
	var cz: float = min((bx_r - ax_r) / (2.0 * tan_h), (by_r - ay_r) / (2.0 * tan_v))
	var cam_pos := right * cx + up * cy + fwd * cz
	var dist := (box.get_center() - cam_pos).dot(fwd)
	cam_pos -= fwd * dist * 0.06
	dist *= 1.06
	var diag := box.size.length()

	var cam := Camera3D.new()
	cam.keep_aspect = Camera3D.KEEP_WIDTH
	cam.fov = FOV_H
	cam.near = max(0.1, dist * 0.0005)
	cam.far = dist + diag * 2.0 + 1000.0
	vp.add_child(cam)
	cam.global_transform = Transform3D(Basis.looking_at(fwd, up), cam_pos)
	cam.current = true

	# Sun from the south-west, 28 degrees high (same as the Blender tool).
	var sun := DirectionalLight3D.new()
	sun.light_energy = 1.8
	sun.light_color = Color(1.0, 0.96, 0.9)
	sun.light_angular_distance = 1.5
	sun.shadow_enabled = true
	sun.directional_shadow_mode = DirectionalLight3D.SHADOW_PARALLEL_4_SPLITS
	sun.directional_shadow_max_distance = dist + diag
	sun.shadow_bias = 0.05
	sun.shadow_normal_bias = 1.5
	var sun_from := Vector3(-sin(deg_to_rad(45.0)), tan(deg_to_rad(28.0)), cos(deg_to_rad(45.0))).normalized()
	vp.add_child(sun)
	sun.global_transform = Transform3D(Basis.looking_at(-sun_from, Vector3.UP), Vector3.ZERO)

	var sky_mat := ProceduralSkyMaterial.new()
	sky_mat.sky_top_color = Color(0.25, 0.45, 0.8)
	sky_mat.sky_horizon_color = Color(0.7, 0.78, 0.88)
	sky_mat.ground_horizon_color = Color(0.7, 0.78, 0.88)
	sky_mat.ground_bottom_color = Color(0.75, 0.8, 0.88)
	var sky := Sky.new()
	sky.sky_material = sky_mat
	var env := Environment.new()
	env.background_mode = Environment.BG_SKY
	env.sky = sky
	env.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	env.ambient_light_energy = 0.4
	env.tonemap_mode = Environment.TONE_MAPPER_LINEAR
	env.ssao_enabled = true
	env.ssao_radius = 4.0
	var we := WorldEnvironment.new()
	we.environment = env
	vp.add_child(we)

	print("godot_shot: %d meshes, %d vertex-colour surfaces (%d materials patched to use them), bounds %s, camera dist %.0f m"
		% [meshes.size(), colour_surfaces, forced_albedo, str(box), dist])

	for i in WARMUP_FRAMES:
		await RenderingServer.frame_post_draw
	var img := vp.get_texture().get_image()
	DirAccess.make_dir_recursive_absolute(out_path.get_base_dir())
	err = img.save_png(out_path)
	if err != OK:
		_fail("cannot write %s (error %d)" % [out_path, err])
		return
	print("godot_shot: wrote %s (%dx%d)" % [out_path, img.get_width(), img.get_height()])
	get_tree().quit(0)


func _collect_meshes(n: Node, out: Array[MeshInstance3D]) -> void:
	if n is MeshInstance3D and (n as MeshInstance3D).mesh != null:
		out.append(n)
	for c in n.get_children():
		_collect_meshes(c, out)


# Ensure surfaces that carry COLOR_0 use it as albedo. Returns how many such surfaces exist.
# Godot's GLTFDocument only enables vertex_color_use_as_albedo for surfaces without a glTF
# material, so materials that do exist are duplicated with the flag switched on.
var forced_albedo := 0

func _ensure_vertex_colour(mi: MeshInstance3D) -> int:
	var count := 0
	var mesh := mi.mesh
	for s in mesh.get_surface_count():
		if not (mesh.surface_get_format(s) & Mesh.ARRAY_FORMAT_COLOR):
			continue
		count += 1
		var mat := mi.get_active_material(s)
		if mat == null:
			var m := StandardMaterial3D.new()
			m.vertex_color_use_as_albedo = true
			m.roughness = 0.9
			mi.set_surface_override_material(s, m)
		elif mat is BaseMaterial3D and not (mat as BaseMaterial3D).vertex_color_use_as_albedo:
			var m2 := (mat as BaseMaterial3D).duplicate() as BaseMaterial3D
			m2.vertex_color_use_as_albedo = true
			mi.set_surface_override_material(s, m2)
			forced_albedo += 1
	return count


func _fail(msg: String) -> void:
	printerr("godot_shot: " + msg)
	get_tree().quit(1)


# Runtime GLTFDocument keeps collision-only nodes visible (the editor importer would
# turn them into shapes): hide them like the editor does.
func _hide_collision(n: Node) -> void:
	var s := String(n.name)
	if n is Node3D and (s.contains("-colonly") or s.contains("_collision") or s.begins_with("UCX_")):
		(n as Node3D).visible = false
	for c in n.get_children():
		_hide_collision(c)
