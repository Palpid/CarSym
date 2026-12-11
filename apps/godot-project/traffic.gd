extends Node3D
## Draws the traffic and the signals that the core reports. Presentation only:
## it decides nothing. Positions, headings and colours come from
## `SimBridge.traffic()` and `SimBridge.enable_traffic()`, already in Godot's
## frame. Vehicles are one MultiMesh (one draw call); signals are two.

## Body colours; a vehicle takes one by its id, with a slight brightness change.
const PAINT := [
	Color(0.80, 0.80, 0.82), Color(0.15, 0.16, 0.18), Color(0.62, 0.10, 0.10),
	Color(0.12, 0.28, 0.55), Color(0.78, 0.74, 0.60), Color(0.30, 0.45, 0.30),
	Color(0.55, 0.57, 0.60), Color(0.85, 0.55, 0.10),
]
## Signal state of the bridge -> lamp that lights.
const GREEN := 0
const AMBER := 1
const RED := 2
const LAMP_ON := [Color(0.1, 1.0, 0.25), Color(1.0, 0.72, 0.05), Color(1.0, 0.08, 0.08)]
const LAMP_OFF := [Color(0.03, 0.14, 0.05), Color(0.16, 0.11, 0.01), Color(0.16, 0.02, 0.02)]
## The post stands at the right of the lane, just past the stop line, with the
## lamps facing back to the traffic. Heights by state: green lowest, red on top.
const POST_SIDE := 2.6
const POST_AHEAD := 0.6
const LAMP_HEIGHTS := [3.1, 3.5, 3.9]

var _vehicles: MultiMeshInstance3D
var _fixtures: MultiMeshInstance3D
var _lamps: MultiMeshInstance3D
var _count := 0
var _signal_states := PackedByteArray()
var _signal_total := 0
## What was sent for each lamp (three per signal).
var _lamp_colors := PackedColorArray()
var _plan_source := ""
var _max_vehicles := 0
## One transform (12 floats) and one colour (4) per vehicle, sent whole.
var _buffer := PackedFloat32Array()


## Builds the drawing for what `SimBridge.enable_traffic` reported.
func setup(info: Dictionary) -> void:
	_plan_source = info.plan_source
	_max_vehicles = info.max_vehicles
	_buffer.resize(_max_vehicles * 16)
	_vehicles = _vehicle_instances(_max_vehicles)
	add_child(_vehicles)
	var positions: PackedVector3Array = info.signal_positions
	var yaws: PackedFloat32Array = info.signal_yaws
	_signal_total = positions.size()
	_fixtures = _fixture_instances(positions, yaws)
	add_child(_fixtures)
	_lamp_colors.resize(positions.size() * 3)
	_lamps = _lamp_instances(positions, yaws)
	add_child(_lamps)


## Draws one reading of `SimBridge.traffic()`.
func show_frame(frame: Dictionary) -> void:
	var ids: PackedInt64Array = frame.ids
	var positions: PackedVector3Array = frame.positions
	var yaws: PackedFloat32Array = frame.yaws
	var lengths: PackedFloat32Array = frame.lengths
	var widths: PackedFloat32Array = frame.widths
	_count = mini(ids.size(), _max_vehicles)
	for i in _count:
		var at := positions[i]
		var cosine := cos(yaws[i])
		var sine := sin(yaws[i])
		var paint := _paint(ids[i])
		var offset := i * 16
		# Rows of a Transform3D that turns by `yaw` about +Y and scales a unit
		# model to the length (x) and width (z) of the vehicle.
		_buffer[offset + 0] = cosine * lengths[i]
		_buffer[offset + 1] = 0.0
		_buffer[offset + 2] = sine * widths[i]
		_buffer[offset + 3] = at.x
		_buffer[offset + 4] = 0.0
		_buffer[offset + 5] = 1.0
		_buffer[offset + 6] = 0.0
		_buffer[offset + 7] = at.y
		_buffer[offset + 8] = -sine * lengths[i]
		_buffer[offset + 9] = 0.0
		_buffer[offset + 10] = cosine * widths[i]
		_buffer[offset + 11] = at.z
		_buffer[offset + 12] = paint.r
		_buffer[offset + 13] = paint.g
		_buffer[offset + 14] = paint.b
		_buffer[offset + 15] = 1.0
	_vehicles.multimesh.buffer = _buffer
	_vehicles.multimesh.visible_instance_count = _count
	_show_signals(frame.signal_states)


func vehicle_count() -> int:
	return _count


func signal_count() -> int:
	return _signal_total


## 0 green, 1 amber, 2 red, per signal, as last drawn.
func signal_states() -> PackedByteArray:
	return _signal_states


## Where vehicle `index` is drawn, and the direction its nose points to.
## Read back from what was sent: a headless run has no renderer to ask.
func vehicle_pose(index: int) -> Transform3D:
	var o := index * 16
	var basis := Basis(
		Vector3(_buffer[o], _buffer[o + 4], _buffer[o + 8]),
		Vector3(_buffer[o + 1], _buffer[o + 5], _buffer[o + 9]),
		Vector3(_buffer[o + 2], _buffer[o + 6], _buffer[o + 10])
	)
	return Transform3D(basis, Vector3(_buffer[o + 3], _buffer[o + 7], _buffer[o + 11]))


func plan_source() -> String:
	return _plan_source


## Which lamp of one signal is lit: 0 (green), 1 (amber), 2 (red) or -1, from
## the colours sent to the renderer.
func lit_lamp(signal_index: int) -> int:
	for lamp in 3:
		if _lamp_colors[signal_index * 3 + lamp].is_equal_approx(LAMP_ON[lamp]):
			return lamp
	return -1


func _show_signals(states: PackedByteArray) -> void:
	if states == _signal_states:
		return
	_signal_states = states
	for i in states.size():
		for lamp in 3:
			var colour: Color = LAMP_ON[lamp] if states[i] == lamp else LAMP_OFF[lamp]
			_lamp_colors[i * 3 + lamp] = colour
			_lamps.multimesh.set_instance_color(i * 3 + lamp, colour)


func _paint(id: int) -> Color:
	var base: Color = PAINT[id % PAINT.size()]
	return base * (0.9 + 0.1 * float((id * 7) % 5) / 4.0)


## A car-like silhouette of unit length and width, +X forward: body, cabin and
## wheel stubs. Vertex colours shade the parts; the instance colour is the paint.
static func car_mesh() -> ArrayMesh:
	var tool := SurfaceTool.new()
	tool.begin(Mesh.PRIMITIVE_TRIANGLES)
	_box(tool, Vector3(0.0, 0.58, 0.0), Vector3(1.0, 0.56, 1.0), Color.WHITE)
	_box(tool, Vector3(-0.06, 1.12, 0.0), Vector3(0.52, 0.52, 0.86), Color(0.30, 0.34, 0.40))
	for x in [-0.32, 0.32]:
		for z in [-0.5, 0.5]:
			_box(tool, Vector3(x, 0.17, z), Vector3(0.18, 0.34, 0.1), Color(0.05, 0.05, 0.05))
	return tool.commit()


## Post, lamp housing and stop line of one signal, in its own frame: +X is the
## heading of the traffic that stops, +Z is to its right.
static func fixture_mesh() -> ArrayMesh:
	var tool := SurfaceTool.new()
	tool.begin(Mesh.PRIMITIVE_TRIANGLES)
	var post := Vector3(POST_AHEAD, 0.0, POST_SIDE)
	_box(tool, post + Vector3(0.0, 1.75, 0.0), Vector3(0.14, 3.5, 0.14), Color(0.22, 0.22, 0.24))
	_box(tool, post + Vector3(0.0, 3.5, 0.0), Vector3(0.3, 1.2, 0.4), Color(0.08, 0.08, 0.09))
	# The stop line itself: a flat white bar across a lane.
	_box(tool, Vector3(-0.2, 0.05, 0.0), Vector3(0.4, 0.04, 3.0), Color(0.92, 0.92, 0.92))
	return tool.commit()


static func _box(tool: SurfaceTool, centre: Vector3, size: Vector3, colour: Color) -> void:
	var cube := BoxMesh.new()
	cube.size = size
	var arrays := cube.get_mesh_arrays()
	var vertices: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
	var normals: PackedVector3Array = arrays[Mesh.ARRAY_NORMAL]
	var indices: PackedInt32Array = arrays[Mesh.ARRAY_INDEX]
	tool.set_color(colour)
	for index in indices:
		tool.set_normal(normals[index])
		tool.add_vertex(vertices[index] + centre)


func _vehicle_instances(capacity: int) -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.transform_format = MultiMesh.TRANSFORM_3D
	multi.use_colors = true
	multi.mesh = car_mesh()
	multi.instance_count = capacity
	multi.visible_instance_count = 0
	return _instances(multi, true)


func _fixture_instances(positions: PackedVector3Array, yaws: PackedFloat32Array) -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.transform_format = MultiMesh.TRANSFORM_3D
	multi.mesh = fixture_mesh()
	multi.instance_count = positions.size()
	for i in positions.size():
		multi.set_instance_transform(i, Transform3D(Basis(Vector3.UP, yaws[i]), positions[i]))
	return _instances(multi, true)


func _lamp_instances(positions: PackedVector3Array, yaws: PackedFloat32Array) -> MultiMeshInstance3D:
	var lamp := SphereMesh.new()
	lamp.radius = 0.14
	lamp.height = 0.28
	lamp.radial_segments = 8
	lamp.rings = 4
	var multi := MultiMesh.new()
	multi.transform_format = MultiMesh.TRANSFORM_3D
	multi.use_colors = true
	multi.mesh = lamp
	multi.instance_count = positions.size() * 3
	for i in positions.size():
		var basis := Basis(Vector3.UP, yaws[i])
		for lamp_index in 3:
			# Lamps face the traffic coming up to the line, so they sit on the
			# side of the housing that looks back along -X.
			var local := Vector3(POST_AHEAD - 0.17, LAMP_HEIGHTS[lamp_index], POST_SIDE)
			multi.set_instance_transform(
				i * 3 + lamp_index, Transform3D(Basis.IDENTITY, positions[i] + basis * local)
			)
			multi.set_instance_color(i * 3 + lamp_index, LAMP_OFF[lamp_index])
	return _instances(multi, false)


func _instances(multi: MultiMesh, shaded: bool) -> MultiMeshInstance3D:
	# Everything is placed anywhere in the world; culling by the mesh's own box
	# would hide it.
	multi.custom_aabb = AABB(Vector3(-3000, -50, -3000), Vector3(6000, 200, 6000))
	var material := StandardMaterial3D.new()
	material.vertex_color_use_as_albedo = true
	if not shaded:
		material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	var instance := MultiMeshInstance3D.new()
	instance.multimesh = multi
	instance.material_override = material
	instance.cast_shadow = (
		GeometryInstance3D.SHADOW_CASTING_SETTING_ON
		if shaded
		else GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	)
	return instance
