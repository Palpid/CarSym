extends Node3D
## Presentation only. Input goes to the Rust simulation as controls, and the
## road, the poses and the catalogue it returns, already in Godot's frame, are
## drawn. No physics nodes and no road geometry of its own.

const Menu := preload("res://menu.gd")
const Look := preload("res://look.gd")
const Car := preload("res://car.gd")

const SEED := 1
const CHASE_DISTANCE := 9.0
const CHASE_HEIGHT := 3.5
const HELP := (
	"W/S/A/D o flechas · E marcha atrás · C cámara · G grabar · R reiniciar · Esc menú\n"
	+ "Mando: gatillos y stick · Y marcha · RB cámara · X grabar · Start reiniciar · Back menú"
)

## Action name -> [keys, gamepad button or -1, gamepad axis or -1, axis sign].
const ACTIONS := {
	"throttle": [[KEY_W, KEY_UP], -1, JOY_AXIS_TRIGGER_RIGHT, 1.0],
	"brake": [[KEY_S, KEY_DOWN, KEY_SPACE], -1, JOY_AXIS_TRIGGER_LEFT, 1.0],
	"steer_left": [[KEY_A, KEY_LEFT], -1, JOY_AXIS_LEFT_X, -1.0],
	"steer_right": [[KEY_D, KEY_RIGHT], -1, JOY_AXIS_LEFT_X, 1.0],
	"toggle_reverse": [[KEY_E], JOY_BUTTON_Y, -1, 0.0],
	"reset": [[KEY_R], JOY_BUTTON_START, -1, 0.0],
	"save": [[KEY_G], JOY_BUTTON_X, -1, 0.0],
	"camera": [[KEY_C], JOY_BUTTON_RIGHT_SHOULDER, -1, 0.0],
	"menu": [[KEY_ESCAPE], JOY_BUTTON_BACK, -1, 0.0],
}

var bridge := SimBridge.new()
var gear := 1
var menu: Menu

## What `SimBridge.start` was last asked for; empty before the first drive.
var _world := {}
## The recording being watched; empty while driving.
var _replay := ""
## What the last save said, shown under the speed.
var _note := ""
var _stage_root: Node3D
var _road: MeshInstance3D
var _car: Car
var _camera: Camera3D
var _interior := false
var _hud: Label
## Set by a failure; only a reset clears it.
var _failed := false


func _ready() -> void:
	_register_actions()
	Look.build_sky(self)

	_camera = Camera3D.new()
	_camera.near = 0.2
	_camera.far = 1500.0
	add_child(_camera)

	var layer := CanvasLayer.new()
	add_child(layer)
	_hud = Look.hud_label()
	layer.add_child(_hud)
	menu = Menu.new()
	layer.add_child(menu)
	menu.drive_requested.connect(start_drive)
	menu.install_requested.connect(install_map)
	menu.replay_requested.connect(start_replay)
	menu.quit_requested.connect(func() -> void: get_tree().quit())
	open_menu()


func _process(delta: float) -> void:
	if menu.visible:
		return
	if Input.is_action_just_pressed("menu"):
		open_menu()
		return
	if Input.is_action_just_pressed("reset"):
		reset()
	if Input.is_action_just_pressed("camera"):
		toggle_camera()
	if _failed:
		return
	if Input.is_action_just_pressed("save"):
		save_recording()
	if Input.is_action_just_pressed("toggle_reverse"):
		gear = -gear
	drive(
		delta,
		Input.get_action_strength("throttle"),
		Input.get_action_strength("brake"),
		# Positive steering turns left, as in the simulation contract.
		Input.get_axis("steer_right", "steer_left")
	)


## Shows the menu with what the core offers; any running world ends.
func open_menu() -> void:
	bridge.stop()
	_clear_stage()
	_hud.visible = false
	_refresh_catalog("")
	_refresh_recordings()
	menu.visible = true
	menu.take_focus()


func install_map(path: String) -> bool:
	var installed := bridge.install_map(path)
	if not installed.ok:
		menu.show_status("No se pudo instalar: " + installed.error, true)
		return false
	_refresh_catalog(installed.id)
	menu.show_status("Mapa instalado: " + installed.id, false)
	return true


func start_drive(map_id: String, vehicle_id: String, spawn_point: String) -> bool:
	_replay = ""
	_world = {
		"seed": SEED,
		"map": {"package": map_id},
		"vehicle": vehicle_id,
		"spawn": {"spawn_point": spawn_point},
	}
	if not reset():
		menu.show_status("No se pudo cargar el mapa: " + _hud.text, true)
		return false
	menu.visible = false
	_hud.visible = true
	return true


func start_replay(recording: String) -> bool:
	_replay = recording
	if not reset():
		menu.show_status("No se pudo reproducir: " + _hud.text, true)
		return false
	menu.visible = false
	_hud.visible = true
	return true


## Saves the drive so far; the core records every one.
func save_recording() -> void:
	if _replay:
		return
	var saved := bridge.save_recording()
	if saved.ok:
		_note = "Grabación guardada: " + saved.name.get_basename()
		if saved.truncated:
			_note += " (recortada: se alcanzó el límite)"
	else:
		_note = "No se pudo guardar la grabación: " + saved.error
	drive(0.0, 0.0, 0.0, 0.0)


## Starts the chosen world, or the recording, again from scratch.
func reset() -> bool:
	var stage := bridge.replay(_replay) if _replay else bridge.start(JSON.stringify(_world))
	_note = ""
	if not stage.ok:
		_fail(stage.error)
		return false
	gear = 1
	_failed = false
	_build_stage(stage)
	drive(0.0, 0.0, 0.0, 0.0)
	return true


## Advances by one render frame and draws the result.
func drive(delta: float, throttle: float, brake: float, steer: float) -> Dictionary:
	var frame := bridge.frame(delta, throttle, brake, steer, gear)
	if not frame.ok:
		_fail(frame.error)
		return frame
	for actor: Dictionary in frame.actors:
		if actor.id != frame.player_id:
			continue
		_car.show_state(actor)
		var state := "Marcha " + ("D" if gear > 0 else "R")
		if frame.has("replay"):
			state = _replay_state(frame)
		_hud.text = "%d km/h   %s   Choques %d\n%s" % [
			roundi(actor.speed * 3.6), state, frame.collisions, HELP
		]
		if _note:
			_hud.text += "\n" + _note
	# A frame that takes no time, as after a reset, snaps the camera into place.
	_place_camera(1.0 - exp(-6.0 * delta) if delta > 0.0 else 1.0)
	return frame


func _replay_state(frame: Dictionary) -> String:
	var result := "sin divergencias"
	if frame.replay.divergence >= 0:
		result = "DIVERGE en el tick %d" % frame.replay.divergence
	var end := " (terminada)" if frame.replay.finished else ""
	return "Reproducción %d/%d%s, %s" % [frame.tick, frame.replay.ticks, end, result]


func toggle_camera() -> void:
	_interior = not _interior
	_apply_camera()


func camera_mode() -> String:
	return "interior" if _interior else "exterior"


func car() -> Node3D:
	return _car


func road() -> MeshInstance3D:
	return _road


func hud_text() -> String:
	return _hud.text


func _refresh_catalog(select: String) -> void:
	var catalog := bridge.catalog()
	if not catalog.ok:
		menu.show_status(catalog.error, true)
		return
	menu.show_catalog(catalog, select)


func _refresh_recordings() -> void:
	var listed := bridge.recordings()
	if not listed.ok:
		menu.show_status(listed.error, true)
		return
	menu.show_recordings(listed.names)


func _fail(message: String) -> void:
	push_error(message)
	_hud.text = message
	_failed = true


func _place_camera(weight: float) -> void:
	var behind := _car.position - _car.basis.x * CHASE_DISTANCE + Vector3.UP * CHASE_HEIGHT
	_camera.position = _camera.position.lerp(behind, weight)
	_camera.look_at(_car.position + Vector3.UP * 0.5)


func _apply_camera() -> void:
	if _car == null:
		return
	_car.set_interior(_interior)
	if not _interior:
		_camera.make_current()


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


func _clear_stage() -> void:
	if _stage_root:
		_stage_root.free()
	_stage_root = null
	_road = null
	_car = null


## Builds what the simulation says exists: road, ground, obstacles and the car.
func _build_stage(stage: Dictionary) -> void:
	_clear_stage()
	_stage_root = Node3D.new()
	add_child(_stage_root)

	_road = Look.road_mesh(stage.road)
	_stage_root.add_child(_road)
	_stage_root.add_child(Look.ground(stage.ground_height))

	for obstacle: Dictionary in stage.obstacles:
		var box := BoxMesh.new()
		box.size = obstacle.size
		var colour := Color(0.72, 0.75, 0.78) if obstacle.barrier else Color(0.85, 0.45, 0.15)
		var node := Look.add_mesh(_stage_root, box, colour, obstacle.position)
		node.quaternion = obstacle.rotation

	_car = Car.new()
	_stage_root.add_child(_car)
	_car.build(stage)
	_apply_camera()
