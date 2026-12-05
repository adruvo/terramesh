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
	var args := PackedStringArray(["generate", "--progress", "--profile", "godot",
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
	var sun := DirectionalLight3D.new()
	sun.name = "Sun"
	sun.rotation_degrees = Vector3(-50, -35, 0)
	sun.shadow_enabled = true
	root.add_child(sun)
	sun.owner = root
	var env := WorldEnvironment.new()
	env.name = "WorldEnvironment"
	var e := Environment.new()
	e.background_mode = Environment.BG_SKY
	var sky := Sky.new()
	var sky_mat := ProceduralSkyMaterial.new()
	sky_mat.ground_bottom_color = Color(0.55, 0.62, 0.68)
	sky_mat.ground_horizon_color = sky_mat.sky_horizon_color
	sky.sky_material = sky_mat
	e.sky = sky
	e.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	e.tonemap_mode = Environment.TONE_MAPPER_FILMIC
	env.environment = e
	root.add_child(env)
	env.owner = root
	var scene := PackedScene.new()
	scene.pack(root)
	var path := dir.path_join(scene_name + ".tscn")
	ResourceSaver.save(scene, path)
	root.free()
	return path
