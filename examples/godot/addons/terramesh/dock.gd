@tool
extends VBoxContainer
## Editor dock: pick a place and size, generate into res://terramesh/<name>/,
## then build and open a scene with the level, sun and sky.

const Runner := preload("res://addons/terramesh/runner.gd")

var _runner := Runner.new()
var _search: LineEdit
var _http: HTTPRequest
var _location: LineEdit
var _size: SpinBox
var _quality: OptionButton
var _name: LineEdit
var _generate: Button
var _cancel: Button
var _status: Label
var _log: TextEdit
var _out_res := ""


func _ready() -> void:
	add_theme_constant_override("separation", 6)
	_add_label("Place")
	var row := HBoxContainer.new()
	_search = LineEdit.new()
	_search.placeholder_text = "Search, e.g. Bratislava"
	_search.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_search.text_submitted.connect(func(_t): _do_search())
	row.add_child(_search)
	var sb := Button.new()
	sb.text = "Search"
	sb.pressed.connect(_do_search)
	row.add_child(sb)
	add_child(row)
	_http = HTTPRequest.new()
	add_child(_http)
	_http.request_completed.connect(_on_search_done)

	_add_label("Centre (latitude, longitude)")
	_location = LineEdit.new()
	_location.text = "48.1435, 17.1070"
	_location.tooltip_text = "Paste coordinates from any map, e.g. 48.1435, 17.1070"
	add_child(_location)

	_add_label("Size (km)")
	_size = SpinBox.new()
	_size.min_value = 0.2
	_size.max_value = 20.0
	_size.step = 0.1
	_size.value = 1.0
	add_child(_size)

	_add_label("Quality")
	_quality = OptionButton.new()
	for q in ["fast", "normal", "high"]:
		_quality.add_item(q)
	_quality.select(1)
	add_child(_quality)

	_add_label("Folder name (under res://terramesh/)")
	_name = LineEdit.new()
	_name.text = "bratislava"
	add_child(_name)

	var buttons := HBoxContainer.new()
	_generate = Button.new()
	_generate.text = "Generate level"
	_generate.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_generate.pressed.connect(_on_generate)
	buttons.add_child(_generate)
	_cancel = Button.new()
	_cancel.text = "Cancel"
	_cancel.disabled = true
	_cancel.pressed.connect(func(): _runner.cancel())
	buttons.add_child(_cancel)
	add_child(buttons)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)
	_log = TextEdit.new()
	_log.editable = false
	_log.custom_minimum_size = Vector2(0, 160)
	_log.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_log)

	_runner.progress.connect(_on_progress)
	_runner.tile.connect(func(d, t): _status.text = "Build meshes: tile %d of %d" % [d + 1, t])
	_runner.log_line.connect(func(l): _log.text += l + "\n")
	_runner.finished.connect(_on_finished)


func _add_label(t: String) -> void:
	var l := Label.new()
	l.text = t
	add_child(l)


func _do_search() -> void:
	var q := _search.text.strip_edges()
	if q == "":
		return
	var url := "https://nominatim.openstreetmap.org/search?format=jsonv2&limit=1&q=" + q.uri_encode()
	_http.request(url, PackedStringArray(["User-Agent: terramesh-godot-plugin"]))
	_status.text = "Searching..."


func _on_search_done(_result: int, code: int, _headers: PackedStringArray, body: PackedByteArray) -> void:
	var v = JSON.parse_string(body.get_string_from_utf8()) if code == 200 else null
	if v is Array and v.size() > 0:
		_location.text = "%s, %s" % [v[0]["lat"], v[0]["lon"]]
		_name.text = String(v[0].get("name", _name.text)).to_snake_case().validate_filename()
		_status.text = v[0]["display_name"]
	else:
		_status.text = "Nothing found."


func _on_generate() -> void:
	var parts := _location.text.split(",")
	if parts.size() != 2 or not parts[0].strip_edges().is_valid_float() or not parts[1].strip_edges().is_valid_float():
		_status.text = "Centre must be 'latitude, longitude'."
		return
	var folder := _name.text.strip_edges().validate_filename()
	if folder == "":
		folder = "level"
	_out_res = "res://terramesh/" + folder
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(_out_res))
	var bbox := Runner.bbox(float(parts[0]), float(parts[1]), _size.value)
	_log.text = ""
	if _runner.start(bbox, ProjectSettings.globalize_path(_out_res), _quality.get_item_text(_quality.selected)):
		_generate.disabled = true
		_cancel.disabled = false
		_status.text = "Starting..."


func _on_progress(stage: String, state: String, ms: int) -> void:
	var label: String = Runner.STAGE_LABELS.get(stage, stage)
	_status.text = label + ("..." if state == "start" else " done (%d ms)" % ms)


func _on_finished(ok: bool) -> void:
	_generate.disabled = false
	_cancel.disabled = true
	if not ok:
		_status.text = "Stopped. See the log."
		return
	_status.text = "Importing into the project..."
	var fs := EditorInterface.get_resource_filesystem()
	if not fs.is_scanning():
		fs.scan()
	# Wait until every GLB and the textures it extracts are imported, then
	# import the GLBs once more so their materials find those textures.
	var files := Runner.level_files(_out_res)
	var deadline := Time.get_ticks_msec() + 600000
	var stable := 0
	while Time.get_ticks_msec() < deadline and stable < 3:
		await get_tree().create_timer(0.5).timeout
		stable = stable + 1 if not fs.is_scanning() and _all_imported(files) else 0
	fs.reimport_files(files)
	await get_tree().process_frame
	var path := Runner.make_scene(_out_res, _out_res.get_file())
	if path != "":
		EditorInterface.open_scene_from_path(path)
		_status.text = "Done: " + path + ". Collisions come from the -col / -colonly nodes."


func _all_imported(files: PackedStringArray) -> bool:
	for f in files:
		if not (FileAccess.file_exists(f + ".import") and ResourceLoader.exists(f)):
			return false
	for f in DirAccess.get_files_at(_out_res):
		if f.ends_with(".png") and not FileAccess.file_exists(_out_res.path_join(f + ".import")):
			return false
	return true
