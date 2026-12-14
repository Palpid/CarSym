extends Node3D
## Presentation only. Input goes to the Rust simulation as controls, and the
## road, the poses and the catalogue it returns, already in Godot's frame, are
## drawn. No physics nodes and no road geometry of its own.

const Menu := preload("res://menu.gd")
const Look := preload("res://look.gd")
const Car := preload("res://car.gd")
const Traffic := preload("res://traffic.gd")
const LoadingScreen := preload("res://loading_screen.gd")
const CityVisuals := preload("res://city_visuals.gd")

const SEED := 1
const CHASE_DISTANCE := 9.0
const CHASE_HEIGHT := 3.5
## Vehicles asked for when traffic is switched on, and the step of [ and ].
const TRAFFIC_DEFAULT := 40
const TRAFFIC_STEP := 10
## Shown only with F1 (`set_details`); the drive HUD is the speed line and what must be said.
const HELP := (
	"W/S/A/D o flechas · E marcha atrás · C cámara · G grabar · R reiniciar · Esc menú · F1 ocultar ayuda\n"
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
	"details": [[KEY_F1], -1, -1, 0.0],
}

## The optional art of the map (docs/ART_PACKAGE.md, "Godot loader"): the script
## is loaded only when a package is found, so that without one nothing changes.
const ART_LOADER := "res://art_loader.gd"
## The optional vehicle art (H3-13, a local-only package): same idea, one more loader.
const VEHICLE_ART_LOADER := "res://vehicle_art.gd"
## While the loading screen is up nothing else needs the frame, so the loader may take more of it.
const LOADING_BUDGET_MS := 30.0
## No progress for this long, or this long in all, and the drive goes on without art.
const LOADING_STALL_MS := 30000
const LOADING_TIMEOUT_MS := 180000
## How long the fallback message stays on the loading screen.
const LOADING_MESSAGE_MS := 3000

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
## The vehicle art: the package found on this machine, what the player chose, the loader
## that builds the models, the chassis of the stage (to pick a model of the right size) and
## why it could not be drawn.
var _vehicle_art_path := ""
var _vehicle_art_quality := "off"
var _vehicle_art: Node3D
var _vehicle_art_note := ""
var _chassis_size := Vector3.ZERO
## The city (OSM buildings) of the map, same idea: the files found for the selected
## map (preset -> path), what the player chose, the node that draws it and why it could not be drawn.
var _city_found := {}
var _city_preset := "off"
var _city: Node3D
var _city_note := ""
## What the loading screen waits for now (the art or the city) and how it names it.
var _loading_target: Node
var _loading_what := "arte"
var _ground_height := 0.0
## The loading screen of the art, shown from the start of a drive until the art
## is ready (or fails, stalls or is cancelled). The simulation is not stepped meanwhile.
var _loading_screen: Control
var _loading := false
var _loading_started_ms := 0
var _loading_progress_ms := 0
var _loading_last_progress := 0.0
var _loading_message_until_ms := 0
var _loading_report := {}
## The loader's frame budget while the loading screen is up, and how long the
## fallback message stays; variables so that tests and measurements can change them.
var loading_budget_ms := LOADING_BUDGET_MS
var loading_message_ms := LOADING_MESSAGE_MS
## F1: the help and the full traffic lines in the HUD.
var _details := false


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
	# Above the HUD and the menu: nothing of the world shows through it.
	var loading_layer := CanvasLayer.new()
	loading_layer.layer = 10
	add_child(loading_layer)
	_loading_screen = LoadingScreen.new()
	loading_layer.add_child(_loading_screen)
	menu.drive_requested.connect(start_drive)
	menu.install_requested.connect(install_map)
	menu.map_selected.connect(_refresh_art)
	menu.map_selected.connect(_refresh_city)
	menu.map_selected.connect(_refresh_vehicle_art)
	menu.replay_requested.connect(start_replay)
	menu.quit_requested.connect(func() -> void: get_tree().quit())
	open_menu()


func _exit_tree() -> void:
	# Threads of cancelled cities that are still running end with the program.
	CityVisuals.reap(true)


func _process(delta: float) -> void:
	if CityVisuals.orphan_count() > 0:
		CityVisuals.reap()
	if menu.visible:
		return
	if _loading:
		_process_loading()
		return
	if Input.is_action_just_pressed("menu"):
		open_menu()
		return
	if Input.is_action_just_pressed("details"):
		set_details(not _details)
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
	_end_loading()
	bridge.stop()
	_clear_stage()
	_clear_art()
	_clear_city()
	_clear_vehicle_art()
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
	_city_preset = menu.city_preset()
	_vehicle_art_quality = menu.vehicle_art_quality()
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
	_city_preset = "off"
	_vehicle_art_quality = "off"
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
	_update_city()
	_update_vehicle_art()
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
		_hud.text = "%d km/h   %s   Choques %d" % [roundi(actor.speed * 3.6), state, frame.collisions]
		if _details:
			_hud.text += "\n" + HELP
		if _note:
			_hud.text += "\n" + _note
		var traffic := traffic_text() if _details else traffic_summary()
		if not traffic.is_empty():
			_hud.text += "\n" + traffic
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


## The one line of traffic that the drive HUD keeps: how many vehicles, and that
## the signal plans are made up; or only the core's refusal. Empty with no traffic.
func traffic_summary() -> String:
	if _traffic == null:
		return _traffic_note
	var text := "Tráfico: %d coches · planes de semáforos SINTÉTICOS (inventados)" % _traffic.vehicle_count()
	return text + ("\n" + _traffic_note if _traffic_note else "")


## F1: shows or hides the help and the full traffic lines.
func set_details(on: bool) -> void:
	_details = on
	_show_traffic_note()


func details() -> bool:
	return _details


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
	if _vehicle_art != null:
		# The loader of this drive draws the new traffic too, asking for the palette it needs.
		_vehicle_art.request(_vehicle_art.traffic_palette())
		_traffic.use_art(_vehicle_art)
		if not _loading and not _vehicle_art.is_ready():
			_begin_loading(_world.map.package, _vehicle_art, "vehículos")
	_draw_traffic()
	return true


func _draw_traffic() -> void:
	var reading := bridge.traffic()
	if reading.ok:
		_traffic.set_viewpoint(_car.position)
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
	menu.show_art(Menu.map_title(map_id), _art_path)


## The loader script, or null when the extension has no art support.
func _art_script() -> Script:
	if not ClassDB.class_exists("ArtPackage"):
		return null
	return load(ART_LOADER)


## Why the last art could not be drawn; never on screen, only in the log and here.
func art_note() -> String:
	return _art_note


## Stops the art and takes it out. The loader is told to stop and joins its
## threads first (`cancel`), leaves the tree, and is freed once the frame is over:
## never `free()` from inside a callback of the tree.
func _clear_art() -> void:
	if _art != null:
		_art.cancel()
		if _art.get_parent() != null:
			_art.get_parent().remove_child(_art)
		_art.queue_free()
	_art = null
	_art_note = ""


## Draws the art around the car when the player chose it. A new loader brings up
## the loading screen and the world stays paused until the art is ready; a reset
## keeps what was built, a different choice starts again.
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
		push_warning(_art_note)
		loader.free()
		return
	_art = loader
	add_child(_art)
	_art.start(_art_quality, Vector2(_car.position.x, -_car.position.z), _ground_height)
	_art.cover_ground(_stage_root)
	_art.lower_road(_road)
	_begin_loading(wanted, _art, "arte")


# --- The city -------------------------------------------------------------------


func city() -> Node3D:
	return _city


## Offers the OSM buildings of the selected map when this machine has a city for it
## that lines up with the map; one that does not is only named in the log.
func _refresh_city(map_id: String) -> void:
	_city_found = {}
	var candidates := CityVisuals.find_cities(map_id)
	for preset: String in candidates:
		var path: String = candidates[preset]
		var checked := CityVisuals.check(path, map_id)
		if checked.ok:
			_city_found[preset] = path
		else:
			push_warning("city: %s no se ofrece: %s" % [path.get_file(), checked.error])
	menu.show_city(_city_found, CityVisuals.PRESET_LABELS)


## Why the last city could not be drawn; never on screen, only in the log and here.
func city_note() -> String:
	return _city_note


## Stops the city and takes it out. Its thread is told to stop and, if it is still
## running, joined later by `CityVisuals.reap`; the node leaves the tree and is freed
## once the frame is over: never `free()` from inside a callback of the tree.
func _clear_city() -> void:
	if _city != null:
		_city.cancel()
		if _city.get_parent() != null:
			_city.get_parent().remove_child(_city)
		_city.queue_free()
	_city = null
	_city_note = ""


## Draws the OSM buildings around the map when the player chose them. Like the art, a
## new city brings up the loading screen and the world stays paused until it is ready;
## a reset keeps what was built. A city that is not the map's frame is refused (log only).
func _update_city() -> void:
	if _replay or _city_preset == "off" or not _city_found.has(_city_preset) or _failed:
		_clear_city()
		return
	if _city != null and _city.preset == _city_preset:
		_city.cover_ground(_stage_root)
		_city.lower_road(_road)
		return
	_clear_city()
	var wanted: String = _world.map.package
	var path: String = _city_found[_city_preset]
	var checked := CityVisuals.check(path, wanted)
	if not checked.ok:
		_city_note = "Ciudad no disponible: " + checked.error
		push_warning(_city_note)
		return
	var city := CityVisuals.new()
	var opened: Dictionary = city.open(path)
	if not opened.ok:
		_city_note = "Ciudad no disponible: " + opened.error
		push_warning(_city_note)
		city.free()
		return
	_city = city
	add_child(_city)
	_city.start(_ground_height)
	_city.cover_ground(_stage_root)
	_city.lower_road(_road)
	if not _loading:
		_begin_loading(wanted, _city, "edificios")


# --- The vehicle art ------------------------------------------------------------


func vehicle_art() -> Node3D:
	return _vehicle_art


## Why the last vehicle art could not be drawn; never on screen, only in the log and here.
func vehicle_art_note() -> String:
	return _vehicle_art_note


## Offers the vehicle art when this machine has its (local-only) package.
func _refresh_vehicle_art(_map_id: String = "") -> void:
	_vehicle_art_path = ""
	if ClassDB.class_exists("ArtPackage"):
		_vehicle_art_path = load(VEHICLE_ART_LOADER).find_vehicle_package()
	menu.show_vehicle_art(_vehicle_art_path)


func _clear_vehicle_art() -> void:
	if _vehicle_art != null:
		_vehicle_art.cancel()
		if _vehicle_art.get_parent() != null:
			_vehicle_art.get_parent().remove_child(_vehicle_art)
		_vehicle_art.queue_free()
	_vehicle_art = null
	_vehicle_art_note = ""


## The model of the package that stands for the player's vehicle: the one of that id when the
## package has it, else the four-wheeled one closest in size to the chassis of the simulation.
func _player_model() -> String:
	var id: String = _world.vehicle
	if _vehicle_art.has_vehicle(id) and id in _vehicle_art.four_wheeled():
		return id
	return _vehicle_art.best_match(_chassis_size)


## Draws the real vehicle models when the player chose them. The loader is built once per
## drive; every reset asks it for the models it needs (the player's and, with traffic, the
## palette) and hands it to the car and the traffic. New models bring the loading screen back.
func _update_vehicle_art() -> void:
	if _replay or _vehicle_art_quality == "off" or _vehicle_art_path.is_empty() or _failed:
		_clear_vehicle_art()
		return
	if _vehicle_art != null and _vehicle_art.quality != _vehicle_art_quality:
		_clear_vehicle_art()
	if _vehicle_art == null:
		var loader := load(VEHICLE_ART_LOADER).new() as Node3D
		var opened: Dictionary = loader.open(_vehicle_art_path)
		if not opened.ok:
			_vehicle_art_note = "Arte de vehículos no disponible: " + opened.error
			push_warning(_vehicle_art_note)
			loader.free()
			return
		_vehicle_art = loader
		add_child(_vehicle_art)
		_vehicle_art.begin(_vehicle_art_quality)
	var model := _player_model()
	var wanted := [model]
	if _traffic != null:
		wanted.append_array(_vehicle_art.traffic_palette())
	_vehicle_art.request(wanted)
	_car.use_art(_vehicle_art, model)
	if _traffic != null:
		_traffic.use_art(_vehicle_art)
	if not _loading and not _vehicle_art.is_ready():
		_begin_loading(_world.map.package, _vehicle_art, "vehículos")


# --- Loading screen -----------------------------------------------------------


func is_loading() -> bool:
	return _loading


func loading_screen() -> Control:
	return _loading_screen


## What the last loading screen did, for tests and the log: `result` (ready,
## cancelled, timeout), `ms`, `what` (arte or edificios) and the loader's `ready_ms`.
func loading_report() -> Dictionary:
	return _loading_report


## `target` is the art or the city: both answer `is_ready`, `ready_progress`, `stats`
## and have a `frame_budget_ms`. With both chosen the art goes first, then the city.
func _begin_loading(map_id: String, target: Node, what: String) -> void:
	_loading = true
	_loading_target = target
	_loading_what = what
	_loading_started_ms = Time.get_ticks_msec()
	_loading_progress_ms = _loading_started_ms
	_loading_last_progress = 0.0
	_loading_message_until_ms = 0
	_loading_report = {}
	# Nothing else needs the frame: a bigger budget loads faster.
	target.frame_budget_ms = loading_budget_ms
	_loading_screen.begin(Menu.map_title(map_id))
	_loading_screen.show_progress(0.0, _loading_status(0.0))


func _loading_status(fraction: float) -> String:
	return "Cargando %s de %s… %d %%" % [_loading_what, Menu.map_title(_world.map.package), floori(fraction * 100.0)]


## One frame of loading: no input reaches the simulation, which is not stepped.
func _process_loading() -> void:
	if _loading_message_until_ms > 0:
		# A fallback message is being read; then the drive goes on without what failed.
		if Time.get_ticks_msec() >= _loading_message_until_ms:
			_finish_loading()
		return
	if Input.is_action_just_pressed("menu") or _loading_screen.take_cancel():
		_cancel_loading()
		return
	if _loading_target == null:
		_end_loading()
		return
	var now := Time.get_ticks_msec()
	if _loading_target.is_ready():
		_loading_report = {
			"result": "ready", "ms": now - _loading_started_ms, "what": _loading_what,
			"ready_ms": _loading_target.stats().ready_ms,
		}
		print("%s: loading screen up for %d ms" % [_loading_what, _loading_report.ms])
		_loading_target.frame_budget_ms = _loading_target.FRAME_BUDGET_MS
		_finish_loading()
		return
	if _loading_target.has_method("has_failed") and _loading_target.has_failed():
		_give_up_loading(_failed_message(false))
		return
	var fraction: float = _loading_target.ready_progress()
	if fraction > _loading_last_progress:
		_loading_last_progress = fraction
		_loading_progress_ms = now
	if now - _loading_progress_ms > loading_stall_ms() or now - _loading_started_ms > loading_timeout_ms():
		_give_up_loading(_failed_message(true))
		return
	_loading_screen.show_progress(fraction, _loading_status(fraction))


## Esc or the Cancel button: what loads stops and the menu comes back.
func _cancel_loading() -> void:
	var elapsed := Time.get_ticks_msec() - _loading_started_ms
	var what := _loading_what
	open_menu()
	_loading_report = {"result": "cancelled", "ms": elapsed, "what": what}
	menu.show_status("Carga de %s cancelada." % what, false)


## What loads stalled or took too long: it is dropped, the world starts again
## without it (nothing has moved) and the screen says so for a few seconds.
func _give_up_loading(message: String) -> void:
	var elapsed := Time.get_ticks_msec() - _loading_started_ms
	var what := _loading_what
	var was_city := _loading_target == _city
	var was_vehicles := _loading_target == _vehicle_art
	push_warning("%s: loading gave up after %d ms at %d %%" % [what, elapsed, floori(_loading_last_progress * 100.0)])
	if was_city:
		_city_preset = "off"
	elif was_vehicles:
		_vehicle_art_quality = "off"
	else:
		_art_quality = "off"
	reset()
	if was_city:
		_city_note = message
	elif was_vehicles:
		_vehicle_art_note = message
	else:
		_art_note = message
	_loading_report = {"result": "timeout", "ms": elapsed, "what": what}
	_loading_screen.show_message(message)
	_loading_message_until_ms = Time.get_ticks_msec() + loading_message_ms


func _failed_message(stalled: bool) -> String:
	if _loading_target == _city:
		return "La carga de los edificios no avanza; se conduce sin ellos." if stalled \
			else "No se pudo cargar la ciudad; se conduce sin ella."
	if _loading_target == _vehicle_art:
		return "La carga de los vehículos no avanza; se conduce con los vehículos básicos."
	return "La carga del arte no avanza; se conduce sin arte."


## The art was ready (or its message was read): the city, when one is still being
## built, is what the screen waits for next.
func _finish_loading() -> void:
	var report := _loading_report
	var finished := _loading_target
	_end_loading()
	# What is still being built is what the screen waits for next: the city, then the vehicles.
	var next: Array = []
	if _city != null and not _city.is_ready() and not _city.has_failed() and finished != _city:
		next = [_city, "edificios"]
	elif _vehicle_art != null and not _vehicle_art.is_ready() and not _vehicle_art.has_failed() and finished != _vehicle_art:
		next = [_vehicle_art, "vehículos"]
	if not next.is_empty():
		_begin_loading(_world.map.package, next[0], next[1])
		_loading_report = report


func _end_loading() -> void:
	_loading = false
	_loading_target = null
	_loading_message_until_ms = 0
	_loading_screen.end()


func loading_stall_ms() -> int:
	return _env_ms("CARSYM_ART_STALL_S", LOADING_STALL_MS)


func loading_timeout_ms() -> int:
	return _env_ms("CARSYM_ART_TIMEOUT_S", LOADING_TIMEOUT_MS)


func _env_ms(name: String, default_ms: int) -> int:
	var given := OS.get_environment(name)
	return int(given.to_float() * 1000.0) if given.is_valid_float() else default_ms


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
	_chassis_size = stage.chassis_size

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
