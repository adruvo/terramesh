# Loads the editor-imported res://level.glb and prints node counts as JSON.
# Exit code 1 when the scene has no meshes, or when collisions were expected
# (argument "expect_collision") and none were created.
extends SceneTree

func _count(n: Node, c: Dictionary) -> void:
	var k := n.get_class()
	c[k] = c.get(k, 0) + 1
	for ch in n.get_children():
		_count(ch, c)

func _init() -> void:
	var args := OS.get_cmdline_user_args()
	var scene: PackedScene = load("res://level.glb")
	if scene == null:
		print('{"error": "level.glb did not import"}')
		quit(1)
		return
	var root := scene.instantiate()
	var c := {}
	_count(root, c)
	print(JSON.stringify(c))
	var ok: bool = c.get("MeshInstance3D", 0) > 0
	if args.has("expect_collision"):
		ok = ok and c.get("CollisionShape3D", 0) > 0
	root.free()
	quit(0 if ok else 1)
