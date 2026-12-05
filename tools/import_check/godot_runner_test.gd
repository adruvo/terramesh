# Headless test of the Godot plugin's runner: generates a level with the CLI the
# plugin finds (TERRAMESH_BIN / PATH) into res://terramesh/test/. Run
# godot_plugin_test.gd after an --import pass to build the scene.
# Args after "--": min_lon,min_lat,max_lon,max_lat (default: Vaduz).
extends SceneTree

const Runner := preload("res://addons/terramesh/runner.gd")
var r := Runner.new()


func _init() -> void:
	var args := OS.get_cmdline_user_args()
	var bbox: String = args[0] if args.size() > 0 else "9.515,47.135,9.535,47.147"
	r.progress.connect(func(s, st, ms): print("stage ", s, " ", st, " ", ms))
	r.log_line.connect(func(l): print(l))
	r.finished.connect(func(ok): print("finished ", ok); quit(0 if ok else 1))
	print("cli ", Runner.cli_path())
	if not r.start(bbox, ProjectSettings.globalize_path("res://terramesh/test"), "normal"):
		quit(1)
