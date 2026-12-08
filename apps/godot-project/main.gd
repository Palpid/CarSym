extends Node3D
## Presentation only. Input goes to the Rust simulation as controls, and the
## poses it returns, already in Godot's frame, are drawn. No physics nodes.

const WORLD := "res://world.json"
const CAMERA_DISTANCE := 9.0
const CAMERA_HEIGHT := 3.5
const ROAD_COLOR := Color(0.22, 0.23, 0.25)
const MARK_COLOR := Color(0.85, 0.85, 0.8)

## Action name -> [keys, gamepad button or -1, gamepad axis or -1, axis sign].
const ACTIONS := {
	"throttle": [[KEY_W, KEY_UP], -1, JOY_AXIS_TRIGGER_RIGHT, 1.0],
	"brake": [[KEY_S, KEY_DOWN, KEY_SPACE], -1, JOY_AXIS_TRIGGER_LEFT, 1.0],
	"steer_left": [[KEY_A, KEY_LEFT], -1, JOY_AXIS_LEFT_X, -1.0],
	"steer_right": [[KEY_D, KEY_RIGHT], -1, JOY_AXIS_LEFT_X, 1.0],
	"toggle_reverse": [[KEY_E], JOY_BUTTON_Y, -1, 0.0],
	"reset": [[KEY_R], JOY_BUTTON_START, -1, 0.0],
}

var bridge := SimBridge.new()
var gear := 1

var _stage_root: Node3D
var _car: Node3D
var _front_wheels: Array[Node3D] = []
var _camera: Camera3D
var _hud: Label
## Set by a failure; only a reset clears it.
var _failed := false


func _ready() -> void:
	_register_actions()
	_build_environment()
	reset()


func _process(delta: float) -> void:
	if Input.is_action_just_pressed("reset"):
		reset()
	if _failed:
		return
	if Input.is_action_just_pressed("toggle_reverse"):
		gear = -gear
	drive(
		delta,
		Input.get_action_strength("throttle"),
		Input.get_action_strength("brake"),
		# Positive steering turns left, as in the simulation contract.
		Input.get_axis("steer_right", "steer_left")
	)


## Starts the world described in WORLD from scratch.
func reset() -> void:
	var stage := bridge.start(FileAccess.get_file_as_string(WORLD))
	if not stage.ok:
		_fail(stage.error)
		return
	gear = 1
	_failed = false
	_build_stage(stage)
	drive(0.0, 0.0, 0.0, 0.0)


## Advances by one render frame and draws the result.
func drive(delta: float, throttle: float, brake: float, steer: float) -> Dictionary:
	var frame := bridge.frame(delta, throttle, brake, steer, gear)
	if not frame.ok:
		_fail(frame.error)
		return frame
	for actor: Dictionary in frame.actors:
		if actor.id != frame.player_id:
			continue
		_car.position = actor.position
		_car.quaternion = actor.rotation
		for wheel in _front_wheels:
			wheel.rotation.y = actor.steer_angle
		_hud.text = "%d km/h   %s   collisions %d\nW/S/A/D or arrows, E reverse, R reset" % [
			roundi(actor.speed * 3.6), "D" if gear > 0 else "R", frame.collisions
		]
	# A frame that takes no time, as after a reset, snaps the camera into place.
	_place_camera(1.0 - exp(-6.0 * delta) if delta > 0.0 else 1.0)
	return frame


func car() -> Node3D:
	return _car


func hud_text() -> String:
	return _hud.text


func _fail(message: String) -> void:
	push_error(message)
	_hud.text = message
	_failed = true


func _place_camera(weight: float) -> void:
	var behind := _car.position - _car.basis.x * CAMERA_DISTANCE + Vector3.UP * CAMERA_HEIGHT
	_camera.position = _camera.position.lerp(behind, weight)
	_camera.look_at(_car.position + Vector3.UP * 0.5)


func _register_actions() -> void:
	for action: String in ACTIONS:
		if InputMap.has_action(action):
			continue
		var binding: Array = ACTIONS[action]
		InputMap.add_action(action, 0.1)
		for key: Key in binding[0]:
			var event := InputEventKey.new()
			event.physical_keycode = key
			InputMap.action_add_event(action, event)
		if binding[1] >= 0:
			var button := InputEventJoypadButton.new()
			button.device = -1
			button.button_index = binding[1]
			InputMap.action_add_event(action, button)
		if binding[2] >= 0:
			var motion := InputEventJoypadMotion.new()
			motion.device = -1
			motion.axis = binding[2]
			motion.axis_value = binding[3]
			InputMap.action_add_event(action, motion)


func _build_environment() -> void:
	var sky := Environment.new()
	sky.background_mode = Environment.BG_COLOR
	sky.background_color = Color(0.55, 0.7, 0.85)
	sky.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	sky.ambient_light_color = Color.WHITE
	sky.ambient_light_energy = 0.4
	var environment := WorldEnvironment.new()
	environment.environment = sky
	add_child(environment)

	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-50.0, -30.0, 0.0)
	add_child(sun)

	var ground := PlaneMesh.new()
	ground.size = Vector2(2000.0, 2000.0)
	_add_mesh(self, ground, ROAD_COLOR, Vector3.ZERO)
	# Painted marks, so that motion is visible on the flat ground.
	var mark := BoxMesh.new()
	mark.size = Vector3(3.0, 0.01, 0.15)
	for step in range(-20, 41):
		for side: float in [-4.0, 4.0]:
			_add_mesh(self, mark, MARK_COLOR, Vector3(step * 8.0, 0.005, side))

	_camera = Camera3D.new()
	_camera.far = 1500.0
	add_child(_camera)

	var layer := CanvasLayer.new()
	_hud = Label.new()
	_hud.position = Vector2(16.0, 12.0)
	_hud.add_theme_font_size_override("font_size", 24)
	layer.add_child(_hud)
	add_child(layer)


## Builds what the simulation says exists: obstacles and the car's dimensions.
func _build_stage(stage: Dictionary) -> void:
	if _stage_root:
		_stage_root.free()
	_stage_root = Node3D.new()
	add_child(_stage_root)
	_front_wheels.clear()

	for obstacle: Dictionary in stage.obstacles:
		var box := BoxMesh.new()
		box.size = obstacle.size
		var node := _add_mesh(_stage_root, box, Color(0.85, 0.45, 0.15), obstacle.position)
		node.rotation.y = obstacle.yaw

	_car = Node3D.new()
	_stage_root.add_child(_car)
	var size: Vector3 = stage.chassis_size
	var chassis := BoxMesh.new()
	chassis.size = size
	_add_mesh(_car, chassis, Color(0.8, 0.1, 0.1), Vector3.ZERO)
	# Cosmetic cabin, so that front and rear can be told apart.
	var cabin := BoxMesh.new()
	cabin.size = Vector3(size.x * 0.45, size.y * 0.6, size.z * 0.9)
	_add_mesh(
		_car, cabin, Color(0.15, 0.2, 0.3),
		Vector3(-size.x * 0.1, (size.y + cabin.size.y) / 2.0, 0.0)
	)

	var tyre := CylinderMesh.new()
	tyre.top_radius = stage.wheel_radius
	tyre.bottom_radius = stage.wheel_radius
	tyre.height = 0.3
	var positions: PackedVector3Array = stage.wheel_positions
	for index in positions.size():
		var wheel := Node3D.new()
		wheel.position = positions[index]
		_car.add_child(wheel)
		var mesh := _add_mesh(wheel, tyre, Color(0.05, 0.05, 0.05), Vector3.ZERO)
		mesh.rotation.x = PI / 2.0
		if index < 2:
			_front_wheels.append(wheel)


func _add_mesh(parent: Node3D, mesh: Mesh, color: Color, at: Vector3) -> MeshInstance3D:
	var material := StandardMaterial3D.new()
	material.albedo_color = color
	var instance := MeshInstance3D.new()
	instance.mesh = mesh
	instance.material_override = material
	instance.position = at
	parent.add_child(instance)
	return instance
