extends Node3D
## Presentation only. Input goes to the Rust simulation as controls, and the
## road, the poses and the catalogue it returns, already in Godot's frame, are
## drawn. No physics nodes and no road geometry of its own.

const Menu := preload("res://menu.gd")
const Look := preload("res://look.gd")
const Car := preload("res://car.gd")
const Traffic := preload("res://traffic.gd")

const SEED := 1
const CHASE_DISTANCE := 9.0
const CHASE_HEIGHT := 3.5
## Vehicles asked for when traffic is switched on, and the step of [ and ].
const TRAFFIC_DEFAULT := 40
const TRAFFIC_STEP := 10
const HELP := (
	"W/S/A/D o flechas · E marcha atrás · C cámara · G grabar · R reiniciar · Esc menú\n"
	+ "T tráfico y semáforos (reinicia el recorrido, sin grabación) · [ ] menos/más coches\n"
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
	"traffic": [[KEY_T], -1, -1, 0.0],
	"traffic_more": [[KEY_BRACKETRIGHT, KEY_KP_ADD, KEY_EQUAL], -1, -1, 0.0],
	"traffic_less": [[KEY_BRACKETLEFT, KEY_KP_SUBTRACT, KEY_MINUS], -1, -1, 0.0],
	"menu": [[KEY_ESCAPE], JOY_BUTTON_BACK, -1, 0.0],
}

## The optional art of the map (docs/ART_PACKAGE.md, "Godot loader"): the script
## is loaded only when a package is found, so that without one nothing changes.
const ART_LOADER := "res://art_loader.gd"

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
## The last traffic reading, for the time of day and demand in the HUD.
var _demand := {}
## Traffic and signals, which come from the core; this is only their drawing.
var _traffic: Node3D
var _traffic_on := false
var _traffic_count := TRAFFIC_DEFAULT
## Why the last traffic request failed, in the core's words.
var _traffic_note := ""
## Set by a failure; only a reset clears it.
var _failed := false
## The art of the map: the package found for the selected map, what the player
## chose, the node that draws it and why it could not be drawn.
var _art_path := ""
var _art_quality := "off"
var _art: Node3D
var _art_note := ""
var _ground_height := 0.0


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
	menu.map_selected.connect(_refresh_art)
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
	if Input.is_action_just_pressed("traffic"):
		toggle_traffic()
	# Shift moves ten times as much: the cap is in the thousands.
	var traffic_step := TRAFFIC_STEP * (10 if Input.is_key_pressed(KEY_SHIFT) else 1)
	if Input.is_action_just_pressed("traffic_more"):
		change_traffic(traffic_step)
	if Input.is_action_just_pressed("traffic_less"):
		change_traffic(-traffic_step)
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
	_clear_art()
	_traffic_on = false
	_traffic_note = ""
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
	_art_quality = menu.art_quality()
	_traffic_on = false
	_traffic_note = ""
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
	_art_quality = "off"
	_traffic_on = false
	_traffic_note = ""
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
	# A new world has no traffic; one that had it gets it again.
	if _traffic_on and not _enable_traffic():
		_traffic_on = false
		_world.erase("recording")
	drive(0.0, 0.0, 0.0, 0.0)
	_update_art()
	return true


## Advances by one render frame and draws the result.
func drive(delta: float, throttle: float, brake: float, steer: float) -> Dictionary:
	var frame := bridge.frame(delta, throttle, brake, steer, gear)
	if not frame.ok:
		_fail(frame.error)
		return frame
	if _traffic != null:
		_draw_traffic()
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
		_hud.text += "\n" + traffic_text()
		if _art != null:
			_hud.text += "\n" + _art.hud_text()
		elif _art_note:
			_hud.text += "\n" + _art_note
	# A frame that takes no time, as after a reset, snaps the camera into place.
	_place_camera(1.0 - exp(-6.0 * delta) if delta > 0.0 else 1.0)
	return frame


## Switches traffic and signals on or off. The core keeps traffic out of
## recorded worlds, and every drive is recorded so that it can be saved, so
## this starts the same world again without the recording (or with it again).
## In a replay it asks the core anyway and shows its refusal.
func toggle_traffic() -> void:
	if _replay or _failed:
		var refused := bridge.enable_traffic(SEED, _traffic_count, true)
		_traffic_note = refused.get("error", "") if not refused.ok else "Tráfico en reproducción"
		_show_traffic_note()
		return
	_traffic_on = not _traffic_on
	if _traffic_on:
		_world["recording"] = false
	else:
		_world.erase("recording")
	_traffic_note = ""
	reset()


## Asks for `step` more vehicles (or fewer), within what the core accepts.
func change_traffic(step: int) -> void:
	var wanted := clampi(_traffic_count + step, 1, bridge.max_traffic_vehicles())
	if not _traffic_on or _replay:
		_traffic_count = wanted
		_show_traffic_note()
		return
	var previous := _traffic_count
	_traffic_count = wanted
	if not _enable_traffic():
		_traffic_count = previous
	_show_traffic_note()


func traffic_view() -> Node3D:
	return _traffic


func traffic_on() -> bool:
	return _traffic_on


func traffic_count() -> int:
	return _traffic_count


## The HUD lines about traffic: how many, the signal mode, and that the signal
## plans are made up (the core calls them `synthetic`).
func traffic_text() -> String:
	if _traffic == null:
		var off := "Tráfico: desactivado, %d coches al activarlo (T)" % _traffic_count
		return off + ("\n" + _traffic_note if _traffic_note else "")
	var colours := [0, 0, 0]
	for state in _traffic.signal_states():
		colours[state] += 1
	var text := (
		"Tráfico: %d coches (máx. %d) · Semáforos: %d, modo %s (verdes %d, ámbar %d, rojos %d)\n"
		% [
			_traffic.vehicle_count(), bridge.max_traffic_vehicles(), _traffic.signal_count(),
			_traffic.plan_source(), colours[0], colours[1], colours[2]
		]
		+ "PLANES DE SEMÁFOROS SINTÉTICOS: inventados, no son los reales de Barcelona"
	)
	text += demand_text()
	return text + ("\n" + _traffic_note if _traffic_note else "")


## The HUD line about the time of day and the demand, as the core reports it.
## The profile source is shown as it comes: `estimate` is a generic curve that
## was made up, not a measurement.
func demand_text() -> String:
	if not _demand.has("hour"):
		return ""
	var hour: float = _demand.hour
	var minutes := int(hour * 60.0) % 1440
	var source: String = _demand.profile_source
	var label: String = source
	if source == "estimate":
		label += " (estimación genérica, no son datos medidos)"
	return (
		"\nHora %02d:%02d · demanda %d %% (objetivo %d coches) · perfil: %s"
		% [floori(minutes / 60.0), minutes % 60, roundi(float(_demand.demand_factor) * 100.0), _demand.target_vehicles, label]
	)


## Starts the traffic of the core, replacing the drawing. False when it says no.
func _enable_traffic() -> bool:
	var info := bridge.enable_traffic(SEED, _traffic_count, true)
	if not info.ok:
		_traffic_note = info.error
		return false
	if _traffic != null:
		_traffic.free()
	_traffic = Traffic.new()
	_stage_root.add_child(_traffic)
	_traffic.setup(info)
	_traffic_note = ""
	_draw_traffic()
	return true


func _draw_traffic() -> void:
	var reading := bridge.traffic()
	if reading.ok:
		_traffic.show_frame(reading)
		_demand = reading
	else:
		_traffic_note = reading.error


## Refreshes the HUD text after a change that does not step the world.
func _show_traffic_note() -> void:
	if _hud.visible and not _failed:
		drive(0.0, 0.0, 0.0, 0.0)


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


func art() -> Node3D:
	return _art


## Offers the art of the selected map when this machine has its package.
func _refresh_art(map_id: String) -> void:
	_art_path = ""
	var script := _art_script()
	if script != null and not map_id.is_empty():
		_art_path = script.find_package(map_id)
	var credits := ""
	var notice := ""
	if script != null:
		credits = script.CREDITS
		notice = script.NOTICE
	menu.show_art(map_id.capitalize().replace(" ", ""), _art_path, credits, notice)


## The loader script, or null when the extension has no art support.
func _art_script() -> Script:
	if not ClassDB.class_exists("ArtPackage"):
		return null
	return load(ART_LOADER)


func _clear_art() -> void:
	if _art != null:
		_art.free()
	_art = null
	_art_note = ""


## Draws the art around the car when the player chose it. The loader keeps
## working over the next frames, so this never waits for it. A reset keeps what
## was built; a different choice starts again.
func _update_art() -> void:
	if _replay or _art_quality == "off" or _art_path.is_empty() or _failed:
		_clear_art()
		return
	if _art != null and _art.quality == _art_quality:
		_art.cover_ground(_stage_root)
		_art.lower_road(_road)
		return
	_clear_art()
	var loader := _art_script().new() as Node3D
	var opened: Dictionary = loader.open(_art_path)
	var wanted: String = _world.map.package
	if not opened.ok:
		_art_note = "Arte no disponible: " + opened.error
	elif opened.map != wanted:
		_art_note = "Arte no disponible: el paquete es de otro mapa"
	if _art_note:
		loader.free()
		return
	_art = loader
	add_child(_art)
	_art.start(_art_quality, Vector2(_car.position.x, -_car.position.z), _ground_height)
	_art.cover_ground(_stage_root)
	_art.lower_road(_road)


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
	_traffic = null


## Builds what the simulation says exists: road, ground, obstacles and the car.
func _build_stage(stage: Dictionary) -> void:
	_clear_stage()
	_stage_root = Node3D.new()
	add_child(_stage_root)
	_ground_height = stage.ground_height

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
