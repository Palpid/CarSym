extends Node3D
## The drawing of one vehicle, sized by the simulation. Its interior is only
## decoration around the driver's camera; +X is forward and -Z is left.

const Look := preload("res://look.gd")

var _front_wheels: Array[Node3D] = []
## The box placeholders (chassis and tyres), hidden once the art of the vehicle is drawn.
var _placeholders: Array[Node3D] = []
## The vehicle art (H3-13): the loader, the model asked for, what was built from it.
var _art: Node3D
var _art_model_id := ""
var _art_root: Node3D
## One entry per wheel of the art: { pivot (steers), spin (rolls), radius, steered }.
var _art_wheels: Array = []
var _art_roll := 0.0
var _last_position := Vector3.ZERO
var _has_last := false
var _sim_contact := 0.0
var _art_model := {}
var _cabin: MeshInstance3D
var _interior: Node3D
var _steering_wheel: MeshInstance3D
var _driver_camera: Camera3D


func build(stage: Dictionary) -> void:
	var size: Vector3 = stage.chassis_size
	var chassis := BoxMesh.new()
	chassis.size = size
	_placeholders.append(Look.add_mesh(self, chassis, Color(0.75, 0.08, 0.08), Vector3.ZERO))
	_sim_contact = stage.wheel_positions[0].y - stage.wheel_radius
	# Cosmetic cabin, so that front and rear can be told apart.
	var cabin := BoxMesh.new()
	cabin.size = Vector3(size.x * 0.45, size.y * 0.6, size.z * 0.9)
	_cabin = Look.add_mesh(
		self, cabin, Color(0.15, 0.2, 0.3),
		Vector3(-size.x * 0.1, (size.y + cabin.size.y) / 2.0, 0.0)
	)
	_build_wheels(stage)
	_build_interior(size)
	set_interior(false)


## Draws the actor as the frame of the bridge describes it.
func show_state(actor: Dictionary) -> void:
	position = actor.position
	quaternion = actor.rotation
	for wheel in _front_wheels:
		wheel.rotation.y = actor.steer_angle
	_steering_wheel.rotation.x = -actor.steer_angle * 4.0
	if _art != null:
		_show_art(actor)


func set_interior(inside: bool) -> void:
	var drawn := _art_root != null
	_cabin.visible = not inside and not drawn
	_interior.visible = inside and not drawn
	if drawn:
		_place_art_camera()
	if inside:
		_driver_camera.make_current()


## Draws the real vehicle `model_id` of the art loader `art` instead of the boxes once its
## model is built (see `vehicle_art.gd`). Presentation only: the wheels turn with the way
## the car actually moved and steer with the angle the simulation reports.
func use_art(art: Node3D, model_id: String) -> void:
	_art = art
	_art_model_id = model_id


func art_applied() -> bool:
	return _art_root != null


func art_model_id() -> String:
	return _art_model_id


## The nodes that spin, steer, and the roll angle, for tests.
func art_wheels() -> Array:
	return _art_wheels


func _show_art(actor: Dictionary) -> void:
	if _art_root == null:
		if not _art.has_model(_art_model_id):
			return
		_apply_art(_art.model(_art_model_id))
	var travel := (position - _last_position).dot(basis.x) if _has_last else 0.0
	_last_position = position
	_has_last = true
	# A jump (a reset) is not rolling.
	if absf(travel) > 10.0:
		travel = 0.0
	for wheel: Dictionary in _art_wheels:
		wheel.roll = fposmod(wheel.roll - travel / wheel.radius, TAU)
		wheel.spin.rotation.z = wheel.roll
		if wheel.steered:
			wheel.pivot.rotation.y = actor.steer_angle


func _apply_art(model: Dictionary) -> void:
	_art_root = Node3D.new()
	_art_root.name = "ArtVehicle"
	# The tyres touch the ground where the simulation's do.
	_art_root.position.y = _sim_contact - model.contact
	add_child(_art_root)
	var body := MeshInstance3D.new()
	body.mesh = model.body
	_art_root.add_child(body)
	for wheel: Dictionary in model.wheels:
		var pivot := Node3D.new()
		pivot.position = wheel.position
		_art_root.add_child(pivot)
		var spin := Node3D.new()
		pivot.add_child(spin)
		var mesh := MeshInstance3D.new()
		mesh.mesh = wheel.mesh
		spin.add_child(mesh)
		_art_wheels.append({
			"pivot": pivot, "spin": spin, "radius": wheel.radius, "steered": wheel.steered, "roll": 0.0,
			"role": wheel.role,
		})
	for node in _placeholders:
		node.visible = false
	_cabin.visible = false
	_interior.visible = false
	_art_model = model
	_place_art_camera()


## The driver's eyes in a real car: a little behind the front axle, at the left,
## a bit above the seat.
func _place_art_camera() -> void:
	if _art_root == null:
		return
	var front := -1.0e9
	var rear := 1.0e9
	var half_track := 0.0
	for wheel: Dictionary in _art_model.wheels:
		front = maxf(front, wheel.position.x)
		rear = minf(rear, wheel.position.x)
		half_track = maxf(half_track, absf(wheel.position.z))
	var wheelbase := front - rear
	var ground: float = _art_root.position.y + _art_model.contact
	_driver_camera.position = Vector3(
		front - wheelbase * 0.55,
		minf(ground + 1.2, _art_root.position.y + _art_model.size.y * 0.5 - 0.25),
		-maxf(half_track, 0.3) * 0.4
	)


func _build_wheels(stage: Dictionary) -> void:
	var tyre := CylinderMesh.new()
	tyre.top_radius = stage.wheel_radius
	tyre.bottom_radius = stage.wheel_radius
	tyre.height = 0.3
	var positions: PackedVector3Array = stage.wheel_positions
	for index in positions.size():
		var wheel := Node3D.new()
		wheel.position = positions[index]
		add_child(wheel)
		var mesh := Look.add_mesh(wheel, tyre, Color(0.05, 0.05, 0.05), Vector3.ZERO)
		mesh.rotation.x = PI / 2.0
		_placeholders.append(wheel)
		if index < 2:
			_front_wheels.append(wheel)


func _build_interior(size: Vector3) -> void:
	_interior = Node3D.new()
	add_child(_interior)
	var deck := size.y / 2.0
	var trim := Color(0.07, 0.07, 0.08)
	var driver_z := -size.z * 0.22

	# Covers the painted deck behind the dashboard.
	var floor_plate := BoxMesh.new()
	floor_plate.size = Vector3(size.x * 0.62, 0.02, size.z * 0.99)
	Look.add_mesh(_interior, floor_plate, trim, Vector3(-size.x * 0.19, deck + 0.012, 0.0))

	var dashboard := BoxMesh.new()
	dashboard.size = Vector3(0.35, 0.14, size.z * 0.96)
	Look.add_mesh(_interior, dashboard, trim, Vector3(size.x * 0.12, deck + 0.07, 0.0))
	var pillar := BoxMesh.new()
	pillar.size = Vector3(0.07, 0.75, 0.07)
	for side: float in [-1.0, 1.0]:
		var node := Look.add_mesh(
			_interior, pillar, trim,
			Vector3(size.x * 0.1, deck + 0.46, side * size.z * 0.47)
		)
		node.rotation.z = 0.45
	var roof := BoxMesh.new()
	roof.size = Vector3(0.3, 0.07, size.z * 0.98)
	Look.add_mesh(_interior, roof, trim, Vector3(size.x * 0.1 - 0.2, deck + 0.82, 0.0))

	var ring := TorusMesh.new()
	ring.inner_radius = 0.15
	ring.outer_radius = 0.185
	var column := Node3D.new()
	column.position = Vector3(size.x * 0.12 - 0.27, deck + 0.22, driver_z)
	column.rotation.z = -0.35
	_interior.add_child(column)
	_steering_wheel = Look.add_mesh(column, ring, trim, Vector3.ZERO)
	# The torus lies in X-Z; this stands it facing the driver.
	_steering_wheel.rotation.z = PI / 2.0
	var spoke := BoxMesh.new()
	spoke.size = Vector3(0.32, 0.02, 0.03)
	Look.add_mesh(_steering_wheel, spoke, trim, Vector3.ZERO).rotation.y = PI / 2.0

	_driver_camera = Camera3D.new()
	_driver_camera.position = Vector3(-size.x * 0.08, deck + 0.52, driver_z)
	_driver_camera.rotation_degrees = Vector3(-6.0, -90.0, 0.0)
	_driver_camera.fov = 78.0
	_driver_camera.near = 0.05
	_driver_camera.far = 1500.0
	add_child(_driver_camera)
