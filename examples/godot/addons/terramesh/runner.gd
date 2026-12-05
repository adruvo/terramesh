@tool
extends RefCounted
## Runs the terramesh command line and turns its output into a scene.
## Used by the dock and by the headless test (tools/import_check/godot_plugin_test.gd).

signal progress(stage: String, state: String, ms: int)
signal tile(done: int, total: int)
signal log_line(text: String)
signal finished(ok: bool)

const STAGE_LABELS := {
	"acquire": "Find and download data",
	"parse": "Read OpenStreetMap",
	"mapdata": "Build the map",
	"ground": "Terrain, roads and water",
	"chunks": "Build meshes",
	"export": "Write files",
}

var _pid := -1
var _thread: Thread
var _cancelled := false


## The CLI: editor setting terramesh/cli_path, else TERRAMESH_BIN, else "terramesh" on PATH.
static func cli_path() -> String:
	if Engine.is_editor_hint() and EditorInterface.get_editor_settings().has_setting("terramesh/cli_path"):
		var p: String = EditorInterface.get_editor_settings().get_setting("terramesh/cli_path")
		if p != "":
			return p
	var env := OS.get_environment("TERRAMESH_BIN")
	if env != "":
		return env
	return "terramesh.exe" if OS.get_name() == "Windows" else "terramesh"


## Bounding box min_lon,min_lat,max_lon,max_lat of a square of `km` around a point.
static func bbox(lat: float, lon: float, km: float) -> String:
	var dlat := km / 2.0 / 111.32
	var dlon := km / 2.0 / (111.32 * cos(deg_to_rad(lat)))
	return "%.6f,%.6f,%.6f,%.6f" % [lon - dlon, lat - dlat, lon + dlon, lat + dlat]


func is_running() -> bool:
	return _pid != -1


## Start generating into `out_dir` (an absolute path). Returns false if the CLI could not start.
func start(bbox_text: String, out_dir: String, quality: String) -> bool:
	# Trees and props as GPU instances: instancing.gd turns them into MultiMeshes.
	var args := PackedStringArray(["generate", "--progress", "--profile", "godot", "--instancing", "on",
		"--bbox", bbox_text, "--quality", quality, "--out", out_dir])
	var info := OS.execute_with_pipe(cli_path(), args, true)
	if info.is_empty():
		log_line.emit("Could not start %s. Set Editor Settings > terramesh/cli_path." % cli_path())
		return false
	_pid = info["pid"]
	_cancelled = false
	_thread = Thread.new()
	_thread.start(_read.bind(info["stdio"], info["stderr"]))
	return true


func cancel() -> void:
	if _pid != -1:
		_cancelled = true
		OS.kill(_pid)


func _read(stdio: FileAccess, stderr: FileAccess) -> void:
	while stdio.is_open() and stdio.get_error() == OK:
		var line := stdio.get_line()
		if line == "" and stdio.get_error() != OK:
			break
		_handle.call_deferred(line)
	var err := stderr.get_as_text()
	_done.call_deferred(err)


func _handle(line: String) -> void:
	if line.begins_with("{"):
		var v = JSON.parse_string(line)
		if v is Dictionary and v.has("event"):
			if v["event"] == "stage":
				progress.emit(v["stage"], v["state"], int(v.get("ms", 0)))
			elif v["event"] == "tile":
				tile.emit(int(v["done"]), int(v["total"]))
			return
	if line != "":
		log_line.emit(line)


func _done(stderr_text: String) -> void:
	if _thread:
		_thread.wait_to_finish()
		_thread = null
	var running := _pid != -1 and OS.is_process_running(_pid)
	var code := OS.get_process_exit_code(_pid) if not running else -1
	_pid = -1
	for l in stderr_text.split("\n"):
		if l.strip_edges() != "":
			log_line.emit(l)
	finished.emit(not _cancelled and code == 0)


## res:// paths of the level's GLB files (level.glb or the tiles) from its manifest.
static func level_files(dir: String) -> PackedStringArray:
	var out := PackedStringArray()
	var manifest = JSON.parse_string(FileAccess.get_file_as_string(dir.path_join("manifest.json")))
	if not manifest is Dictionary:
		return out
	if manifest["files"].has("tiles"):
		for t in manifest["files"]["tiles"]:
			out.append(dir.path_join(t["file"]))
	else:
		out.append(dir.path_join(manifest["files"]["level"]))
	return out


## Build a scene that instances the level (or every tile) with a sun and sky,
## save it as <dir>/<name>.tscn and return its path. `dir` is a res:// folder
## whose GLB files are already imported.
static func make_scene(dir: String, scene_name: String) -> String:
	var manifest = JSON.parse_string(FileAccess.get_file_as_string(dir.path_join("manifest.json")))
	if not manifest is Dictionary:
		push_error("Terramesh: no manifest.json in " + dir)
		return ""
	var root := Node3D.new()
	root.name = scene_name.to_pascal_case() if scene_name != "" else "Level"
	var files := level_files(dir)
	for f in files:
		var packed: PackedScene = load(f)
		if packed == null:
			push_error("Terramesh: could not load " + f + " (not imported yet?)")
			continue
		var inst := packed.instantiate()
		inst.name = f.get_file().get_basename()
		root.add_child(inst)
		inst.owner = root
	# A camera looking at the whole level (glTF: x east, -z north; real heights).
	var size: float = manifest.get("chunk_size", 256.0)
	var lo := Vector2(INF, INF)
	var hi := Vector2(-INF, -INF)
	for c in manifest["chunks"]:
		lo = lo.min(Vector2(c["origin"][0], c["origin"][1]))
		hi = hi.max(Vector2(c["origin"][0] + size, c["origin"][1] + size))
	var hr: Array = manifest.get("height_range", [0.0, 0.0])
	var centre := Vector3((lo.x + hi.x) / 2.0, (hr[0] + hr[1]) / 2.0, -(lo.y + hi.y) / 2.0)
	var extent := maxf(hi.x - lo.x, hi.y - lo.y)
	var cam := Camera3D.new()
	cam.name = "Camera"
	cam.far = extent * 6.0
	root.add_child(cam)
	cam.owner = root
	cam.look_at_from_position(centre + Vector3(-extent * 0.2, hr[1] - centre.y + extent * 0.45, extent * 0.55), centre)
	_add_lighting(root, extent)
	var scene := PackedScene.new()
	scene.pack(root)
	var path := dir.path_join(scene_name + ".tscn")
	ResourceSaver.save(scene, path)
	root.free()
	return path


## Sun, sky and post-processing for a realistic daylight look. Keep in sync with
## tools/screenshots/godot/shot.gd. Shadows reach `extent` metres (at most 4 km).
static func _add_lighting(root: Node3D, extent: float) -> void:
	var sun := DirectionalLight3D.new()
	sun.name = "Sun"
	sun.light_energy = 2.2
	sun.light_color = Color(1.0, 0.94, 0.85)
	sun.light_angular_distance = 0.8
	sun.shadow_enabled = true
	sun.directional_shadow_mode = DirectionalLight3D.SHADOW_PARALLEL_4_SPLITS
	sun.directional_shadow_blend_splits = true
	sun.directional_shadow_max_distance = minf(extent * 1.5, 4000.0)
	sun.shadow_bias = 0.03
	sun.shadow_normal_bias = 1.0
	# From the south-west (glTF: -z is north), 35 degrees above the horizon.
	var sun_from := Vector3(-sin(deg_to_rad(45.0)), tan(deg_to_rad(35.0)), cos(deg_to_rad(45.0))).normalized()
	sun.transform = Transform3D(Basis.looking_at(-sun_from, Vector3.UP), Vector3.ZERO)
	root.add_child(sun)
	sun.owner = root

	var sky_mat := ProceduralSkyMaterial.new()
	sky_mat.sky_top_color = Color(0.3, 0.48, 0.78)
	sky_mat.sky_horizon_color = Color(0.74, 0.8, 0.87)
	sky_mat.sky_curve = 0.12
	sky_mat.ground_horizon_color = Color(0.74, 0.8, 0.87)
	sky_mat.ground_bottom_color = Color(0.42, 0.42, 0.4)
	sky_mat.sun_angle_max = 20.0
	var sky := Sky.new()
	sky.sky_material = sky_mat
	var e := Environment.new()
	e.background_mode = Environment.BG_SKY
	e.sky = sky
	e.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	e.ambient_light_energy = 0.9
	e.reflected_light_source = Environment.REFLECTION_SOURCE_SKY
	e.tonemap_mode = Environment.TONE_MAPPER_AGX
	e.tonemap_exposure = 1.1
	e.ssao_enabled = true
	e.ssao_radius = 2.0
	e.ssao_intensity = 1.6
	e.ssil_enabled = true
	e.ssil_radius = 6.0
	e.glow_enabled = true
	e.glow_intensity = 0.25
	e.glow_bloom = 0.03
	e.fog_enabled = true
	e.fog_light_color = Color(0.72, 0.78, 0.86)
	e.fog_density = 0.00012
	e.fog_aerial_perspective = 0.6
	e.fog_sky_affect = 0.0
	e.adjustment_enabled = true
	e.adjustment_saturation = 1.08
	var env := WorldEnvironment.new()
	env.name = "WorldEnvironment"
	env.environment = e
	root.add_child(env)
	env.owner = root
