@tool
extends EditorPlugin
## Adds the Terramesh dock to the editor.

var _dock: Control


func _enter_tree() -> void:
	_dock = preload("res://addons/terramesh/dock.gd").new()
	_dock.name = "Terramesh"
	add_control_to_dock(DOCK_SLOT_LEFT_UR, _dock)


func _exit_tree() -> void:
	if _dock:
		remove_control_from_docks(_dock)
		_dock.queue_free()
		_dock = null
