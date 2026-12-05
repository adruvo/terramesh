@tool
extends EditorPlugin
## Adds the Terramesh dock to the editor and the glTF instancing importer.

var _dock: Control
var _instancing: GLTFDocumentExtension


func _enter_tree() -> void:
	_instancing = preload("res://addons/terramesh/instancing.gd").new()
	GLTFDocument.register_gltf_document_extension(_instancing)
	_dock = preload("res://addons/terramesh/dock.gd").new()
	_dock.name = "Terramesh"
	add_control_to_dock(DOCK_SLOT_LEFT_UR, _dock)


func _exit_tree() -> void:
	if _instancing:
		GLTFDocument.unregister_gltf_document_extension(_instancing)
		_instancing = null
	if _dock:
		remove_control_from_docks(_dock)
		_dock.queue_free()
		_dock = null
