extends Node3D
## The drawing of one vehicle, sized by the simulation. Its interior is only
## decoration around the driver's camera; +X is forward and -Z is left.

const Look := preload("res://look.gd")

var _front_wheels: Array[Node3D] = []
var _cabin: MeshInstance3D
var _interior: Node3D
var _steering_wheel: MeshInstance3D
var _driver_camera: Camera3D


func build(stage: Dictionary) -> void:
	var size: Vector3 = stage.chassis_size
	var chassis := BoxMesh.new()
	chassis.size = size
	Look.add_mesh(self, chassis, Color(0.75, 0.08, 0.08), Vector3.ZERO)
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


func set_interior(inside: bool) -> void:
	_cabin.visible = not inside
	_interior.visible = inside
	if inside:
		_driver_camera.make_current()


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
