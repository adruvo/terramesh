@tool
extends GLTFDocumentExtension
## Imports glTF EXT_mesh_gpu_instancing nodes (Terramesh trees and props) as
## MultiMeshInstance3D: one draw call per model and chunk instead of one merged
## mesh. Godot 4.7 does not read the extension itself yet (godot PR #112866).

const EXT := "EXT_mesh_gpu_instancing"


func _get_supported_extensions() -> PackedStringArray:
	return PackedStringArray([EXT])


func _parse_node_extensions(_state: GLTFState, gltf_node: GLTFNode, extensions: Dictionary) -> Error:
	if extensions.has(EXT):
		gltf_node.set_additional_data(EXT, extensions[EXT])
	return OK


func _generate_scene_node(state: GLTFState, gltf_node: GLTFNode, _scene_parent: Node) -> Node3D:
	var ext = gltf_node.get_additional_data(EXT)
	if ext == null or gltf_node.mesh < 0:
		return null
	var attrs: Dictionary = ext.get("attributes", {})
	var t := _floats(state, attrs.get("TRANSLATION", -1))
	var r := _floats(state, attrs.get("ROTATION", -1))
	var s := _floats(state, attrs.get("SCALE", -1))
	var count := t.size() / 3
	if count == 0:
		return null
	var importer_mesh: ImporterMesh = state.get_meshes()[gltf_node.mesh].mesh
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.mesh = importer_mesh.get_mesh()
	mm.instance_count = count
	for i in count:
		var q := Quaternion(r[i * 4], r[i * 4 + 1], r[i * 4 + 2], r[i * 4 + 3]) if r.size() >= (i + 1) * 4 else Quaternion.IDENTITY
		var sc := Vector3(s[i * 3], s[i * 3 + 1], s[i * 3 + 2]) if s.size() >= (i + 1) * 3 else Vector3.ONE
		var b := Basis(q).scaled(sc)
		mm.set_instance_transform(i, Transform3D(b, Vector3(t[i * 3], t[i * 3 + 1], t[i * 3 + 2])))
	var node := MultiMeshInstance3D.new()
	node.multimesh = mm
	return node


## Float data of a tightly packed FLOAT accessor (what Terramesh writes).
func _floats(state: GLTFState, index) -> PackedFloat32Array:
	if typeof(index) != TYPE_INT and typeof(index) != TYPE_FLOAT:
		return PackedFloat32Array()
	var accessors := state.get_accessors()
	if int(index) < 0 or int(index) >= accessors.size():
		return PackedFloat32Array()
	var acc: GLTFAccessor = accessors[int(index)]
	var view: GLTFBufferView = state.get_buffer_views()[acc.buffer_view]
	var bytes := view.load_buffer_view_data(state)
	var comps: int = {"VEC2": 2, "VEC3": 3, "VEC4": 4}.get(_type_name(acc), 1)
	var start := acc.byte_offset
	return bytes.slice(start, start + acc.count * comps * 4).to_float32_array()


func _type_name(acc: GLTFAccessor) -> String:
	match acc.accessor_type:
		GLTFAccessor.TYPE_VEC2: return "VEC2"
		GLTFAccessor.TYPE_VEC3: return "VEC3"
		GLTFAccessor.TYPE_VEC4: return "VEC4"
	return "SCALAR"
