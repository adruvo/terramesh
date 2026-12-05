# Headless test of the Godot plugin's scene builder: run after generating a level
# into res://terramesh/test/ and importing. Exit 1 if the scene has no meshes or
# no collision shapes.
extends SceneTree

const Runner := preload("res://addons/terramesh/runner.gd")


func _count(n: Node, c: Dictionary) -> void:
	c[n.get_class()] = c.get(n.get_class(), 0) + 1
	for ch in n.get_children():
		_count(ch, c)


func _init() -> void:
	var path := Runner.make_scene("res://terramesh/test", "test")
	if path == "":
		quit(1)
		return
	var scene: PackedScene = load(path)
	var root := scene.instantiate()
	var c := {}
	_count(root, c)
	print("plugin scene ", JSON.stringify(c))
	var ok: bool = c.get("MeshInstance3D", 0) > 0 and c.get("CollisionShape3D", 0) > 0 and c.get("DirectionalLight3D", 0) == 1
	root.free()
	quit(0 if ok else 1)
