extends Node3D
## Presentation only: draws the buildings, trees and street furniture of an
## optional city glb (docs/CITY_VISUALS.md, "Godot node") around the road of the
## simulation. It reads no simulation state: it needs the selected map's id to
## find a file and the map's frame origin to refuse a city that does not line up.
## No collision, no physics, nothing here runs unless the player asks.
##
## The glb comes from `ci/build-city.sh` (`apps/city-visuals/city_pack.py` makes
## the game-ready one: merged per 128 m cell and kind, few materials). One that
## was not packed also loads; its OSM2World roads are then dropped here, by name.
##
## The work is split so that the UI never waits: a worker thread (a RefCounted
## object, never a method of this node) runs `GLTFDocument`; the main thread then
## hangs the meshes in the tree a few at a time within a time budget per frame.

signal finished

const Credits := preload("res://credits.gd")
const ENV_CITY := "CARSYM_CITY_GLB"
const CLI_CITY := "--city="
const PRESETS := ["cc0", "local-carla"]
const PRESET_LABELS := {"cc0": "Estilo CC0", "local-carla": "Estilo CARLA (local)"}
## Time a frame may spend on hanging meshes in the scene; the game raises it while its loading screen is up.
const FRAME_BUDGET_MS := 5.0
## A plain ground under the city: far enough that the camera never sees its edge. It lies this far
## (metres) below the ground of the simulation, which is below the lowered road drawing.
const GROUND_SIZE := 6000.0
const GROUND_DEPTH := 0.10
const GROUND_COLOR := Color(0.40, 0.40, 0.38)
## How far the road of the simulation is drawn below the city's pavement, in metres.
const ROAD_LOWERING := 0.05
## Per kind of mesh: whether it casts shadows and how far away it is still drawn (0: always).
const KINDS := {
	"buildings": {"shadow": true, "range": 0.0},
	"props": {"shadow": false, "range": 260.0},
	"ground": {"shadow": false, "range": 0.0},
	"water": {"shadow": false, "range": 0.0},
}
## Longest header (the JSON chunk of the glb) that is read to check a city.
const MAX_HEADER_BYTES := 16 * 1024 * 1024
## Two origins closer than this many degrees (about 0.2 m) are the same frame.
const ORIGIN_TOLERANCE := 2e-6
## The glb of an unpacked city carries OSM2World's roads under these names and materials.
const ROAD_NODE_PREFIX := "Road"
const ROAD_MATERIAL_PREFIXES := ["ASPHALT", "Asphalt", "ROAD_MARKING", "road_", "SETT"]


## What the thread runs. It is not the node: a thread that runs a method of an
## object keeps it locked ("can't be freed") for as long as the call lasts.
## Everything the thread shares lives here, behind its mutex.
class Worker:
	extends RefCounted

	var path := ""
	var mutex := Mutex.new()
	var cancelled := false
	var done := false
	var error := ""
	var scene: Node
	var parse_ms := 0
	var generate_ms := 0
	## For tests: time the thread waits, in slices that notice a cancel, before it starts.
	var hold_ms := 0

	## The worker thread: no scene tree here, only the document and its scene (not in the tree).
	func load() -> void:
		var waited := 0
		while waited < hold_ms and not cancelled:
			OS.delay_msec(5)
			waited += 5
		var result: Node = null
		var failure := ""
		if not cancelled:
			var began := Time.get_ticks_msec()
			var document := GLTFDocument.new()
			var state := GLTFState.new()
			var status := document.append_from_file(path, state)
			parse_ms = Time.get_ticks_msec() - began
			if status != OK:
				failure = "no se pudo leer el glb (%s)" % error_string(status)
			elif not cancelled:
				var generated := Time.get_ticks_msec()
				result = document.generate_scene(state)
				generate_ms = Time.get_ticks_msec() - generated
				if result == null:
					failure = "el glb no tiene escena"
		mutex.lock()
		scene = result
		error = failure
		done = true
		mutex.unlock()

	func is_done() -> bool:
		mutex.lock()
		var finished_now := done
		mutex.unlock()
		return finished_now

	## Takes the scene (once); the caller owns it.
	func take_scene() -> Node:
		mutex.lock()
		var taken := scene
		scene = null
		mutex.unlock()
		return taken

	## Frees what the thread made when nobody took it.
	func discard() -> void:
		var left := take_scene()
		if left != null:
			left.free()


## Threads of loaders that were cancelled while still running: they are joined by
## `reap`, not by the node, so that leaving the menu never waits for a glb.
static var _orphans: Array = []

var preset := ""
var frame_budget_ms := FRAME_BUDGET_MS
## Test hook, see `Worker.hold_ms`: what a new loader waits before its thread starts reading.
static var default_hold_ms := 0
var hold_ms := default_hold_ms

var _path := ""
var _info := {}
var _worker: Worker
var _thread: Thread
var _queue: Array = []
var _total := 0
var _adopted := 0
var _root: Node3D
## The node under which the meshes hang: the glTF root (it carries the Z-up to Y-up rotation).
var _holder: Node
var _started_ms := 0
var _running := false
var _cancelled := false
var _city_ready := false
var _high := 0.0
var _stats := {
	"nodes": 0, "meshes": 0, "surfaces": 0, "materials": 0, "textures": 0, "vertices": 0,
	"dropped": 0, "packed": false, "parse_ms": 0, "generate_ms": 0, "adopt_ms": 0,
	"ready_ms": 0, "worst_step_ms": 0.0,
}


# --- Finding and checking a city ------------------------------------------------


## The cities this machine has for `map_id`, as {preset: path}. A path given by the
## environment (`CARSYM_CITY_GLB`) or the command line (`-- --city=PATH`) is the only
## candidate when it is set; its preset is the one the file says it has. Otherwise
## `<data dir>/city/<map>-<preset>.glb` and, in a checkout and for the Eixample,
## the output of `ci/build-city.sh` under `data/raw/city/out/<preset>/`.
static func find_cities(map_id: String) -> Dictionary:
	var found := {}
	if map_id.is_empty():
		return found
	var given := OS.get_environment(ENV_CITY)
	if given.is_empty():
		for argument in OS.get_cmdline_user_args():
			if argument.begins_with(CLI_CITY):
				given = argument.trim_prefix(CLI_CITY)
	if not given.is_empty():
		if FileAccess.file_exists(given):
			var header := read_header(given)
			found[header.preset if header.ok else _preset_from_name(given)] = given
		return found
	var data := data_dir()
	var raw := ProjectSettings.globalize_path("res://").path_join("../../data/raw/city/out")
	for name: String in PRESETS:
		var candidates := [data.path_join("city").path_join("%s-%s.glb" % [map_id, name])]
		if map_id == "eixample":
			candidates.append(raw.path_join(name).path_join("city-%s.game.glb" % name).simplify_path())
			candidates.append(raw.path_join(name).path_join("city-%s.glb" % name).simplify_path())
		for candidate: String in candidates:
			if FileAccess.file_exists(candidate):
				found[name] = candidate
				break
	return found


static func data_dir() -> String:
	var data := OS.get_environment("CARSYM_DATA_DIR")
	return data if not data.is_empty() else OS.get_data_dir().path_join("carsym")


static func _preset_from_name(path: String) -> String:
	return "local-carla" if "local-carla" in path.get_file() else "cc0"


## Reads only the JSON chunk of a glb: {ok, error, origin (Vector2 lat, lon of the
## frame the converter recorded), preset, packed}. Bounded, never the geometry.
static func read_header(path: String) -> Dictionary:
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		return {"ok": false, "error": "no se puede abrir el glb"}
	var intro := file.get_buffer(20)
	if intro.size() < 20 or intro.slice(0, 4).get_string_from_ascii() != "glTF" or intro.decode_u32(16) != 0x4E4F534A:
		return {"ok": false, "error": "no es un glb 2.0"}
	var length := intro.decode_u32(12)
	if length == 0 or length > MAX_HEADER_BYTES:
		return {"ok": false, "error": "cabecera del glb fuera de límites"}
	var parsed: Variant = JSON.parse_string(file.get_buffer(length).get_string_from_utf8())
	if not (parsed is Dictionary):
		return {"ok": false, "error": "cabecera del glb ilegible"}
	var scenes: Array = parsed.get("scenes", [])
	var extras: Dictionary = scenes[0].get("extras", {}) if not scenes.is_empty() and scenes[0] is Dictionary else {}
	var frame: Dictionary = extras.get("carsym_frame", {})
	var origin: Array = frame.get("projection_origin_lat_lon", [])
	if origin.size() != 2 or not (origin[0] is float or origin[0] is int) or not (origin[1] is float or origin[1] is int):
		return {"ok": false, "error": "el glb no registra el origen de su marco (no es una ciudad de CarSym)"}
	var city: Dictionary = extras.get("carsym_city", {})
	var name: String = city.get("preset", "")
	return {
		"ok": true, "error": "",
		"origin": Vector2(float(origin[0]), float(origin[1])),
		"preset": name if name in PRESETS else _preset_from_name(path),
		"packed": bool(city.get("packed", false)),
	}


## The frame origin (lat, lon) of the map `map_id`, read from the header of its
## OpenDRIVE inside the `.carsymmap` the simulation uses: {ok, error, origin}.
## Candidates: the installed package, then the one of a checkout.
static func map_origin(map_id: String) -> Dictionary:
	for candidate: String in [
		data_dir().path_join("maps").path_join(map_id + ".carsymmap"),
		ProjectSettings.globalize_path("res://").path_join("../../assets/maps").path_join(map_id).path_join(map_id + ".carsymmap").simplify_path(),
	]:
		if FileAccess.file_exists(candidate):
			return origin_from_package(candidate)
	return {"ok": false, "error": "no se encuentra el paquete del mapa %s para comprobar el marco" % map_id}


## The origin of the `map.xodr` of a ustar `.carsymmap`; reads only its header.
static func origin_from_package(path: String) -> Dictionary:
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		return {"ok": false, "error": "no se puede abrir el paquete del mapa"}
	var offset := 0
	for _entry in 64:
		file.seek(offset)
		var header := file.get_buffer(512)
		if header.size() < 512 or header[0] == 0:
			break
		var name := header.slice(0, 100).get_string_from_utf8()
		var size := _octal(header.slice(124, 135))
		if name == "map.xodr" or name.ends_with("/map.xodr"):
			var text := file.get_buffer(mini(size, 8192)).get_string_from_utf8()
			var found := RegEx.create_from_string("lat_0=([-0-9.]+)\\s+\\+lon_0=([-0-9.]+)").search(text)
			if found == null:
				return {"ok": false, "error": "el mapa no registra su origen (geoReference)"}
			return {"ok": true, "error": "", "origin": Vector2(found.get_string(1).to_float(), found.get_string(2).to_float())}
		offset += 512 + ((size + 511) / 512) * 512
	return {"ok": false, "error": "el paquete del mapa no tiene map.xodr"}


static func _octal(bytes: PackedByteArray) -> int:
	var value := 0
	for byte in bytes:
		if byte >= 48 and byte <= 55:
			value = value * 8 + byte - 48
		elif value > 0 or byte == 0:
			break
	return value


## True when the two frame origins are the same point of the Earth within a few decimetres.
static func aligned(city_origin: Vector2, map_frame: Vector2) -> bool:
	return absf(city_origin.x - map_frame.x) <= ORIGIN_TOLERANCE and absf(city_origin.y - map_frame.y) <= ORIGIN_TOLERANCE


## Checks a city file against a map: {ok, error, preset}. A city whose frame is not the
## map's, one that cannot be read and a map whose origin is unknown are all refused:
## a city that does not line up must never be drawn.
static func check(path: String, map_id: String) -> Dictionary:
	var header := read_header(path)
	if not header.ok:
		return header
	var frame := map_origin(map_id)
	if not frame.ok:
		return {"ok": false, "error": frame.error}
	if not aligned(header.origin, frame.origin):
		return {
			"ok": false,
			"error": "la ciudad está en otro marco (%s) que el mapa (%s)" % [header.origin, frame.origin],
		}
	return {"ok": true, "error": "", "preset": header.preset, "origin": header.origin, "packed": header.packed}


## Joins the threads of cancelled loaders that have finished (all of them with
## `wait`, for the end of the program) and frees what they made.
static func reap(wait := false) -> void:
	var left: Array = []
	for orphan: Dictionary in _orphans:
		var thread: Thread = orphan.thread
		if wait or not thread.is_alive():
			thread.wait_to_finish()
			orphan.worker.discard()
		else:
			left.append(orphan)
	_orphans = left


static func orphan_count() -> int:
	return _orphans.size()


# --- Loading ----------------------------------------------------------------------


## Opens a city file; the same dictionary as `read_header`.
func open(path: String) -> Dictionary:
	var header := read_header(path)
	if header.ok:
		_path = path
		_info = header
		preset = header.preset
		_stats.packed = header.packed
	return header


func info() -> Dictionary:
	return _info


## Starts loading. `ground_height` is the height of the ground of the simulation, in Godot's frame.
func start(ground_height: float) -> void:
	assert(not _path.is_empty())
	reap()
	_started_ms = Time.get_ticks_msec()
	print("city: %s (%s)" % [Credits.city_log(preset), _path.get_file()])
	_cancelled = false
	_city_ready = false
	_running = true
	_worker = Worker.new()
	_worker.path = _path
	_worker.hold_ms = hold_ms
	_thread = Thread.new()
	_thread.start(_worker.load)
	_add_ground(ground_height)
	set_process(true)


func _ready() -> void:
	set_process(_running)


## Leaving the scene ends the work (see `cancel`).
func _exit_tree() -> void:
	cancel()


## Stops the work for good and returns at once: the thread is told to stop and, when it
## has not finished, joined later by `reap` (the game does it every frame while one
## is left). Safe to call twice; afterwards the node can be freed.
func cancel() -> void:
	_running = false
	_cancelled = true
	set_process(false)
	_queue.clear()
	if _worker != null:
		_worker.cancelled = true
	if _thread != null:
		if _thread.is_alive():
			_orphans.append({"thread": _thread, "worker": _worker})
		else:
			_thread.wait_to_finish()
			_worker.discard()
	_thread = null


func _process(_delta: float) -> void:
	step(frame_budget_ms)


## Does a little of the work, at most about `budget_ms` of the main thread.
## True when the whole city hangs in the scene.
func step(budget_ms: float) -> bool:
	if _city_ready or not _running:
		return _city_ready
	var began := Time.get_ticks_usec()
	var limit := began + int(budget_ms * 1000.0)
	if _root == null:
		if not _worker.is_done():
			return false
		_thread.wait_to_finish()
		_thread = null
		if _worker.error != "":
			push_warning("city: " + _worker.error)
			_running = false
			set_process(false)
			return false
		_take_scene()
	while not _queue.is_empty() and Time.get_ticks_usec() < limit:
		_adopt(_queue.pop_front())
		_adopted += 1
	_stats.adopt_ms += (Time.get_ticks_usec() - began) / 1000.0
	_stats.worst_step_ms = maxf(_stats.worst_step_ms, (Time.get_ticks_usec() - began) / 1000.0)
	if _queue.is_empty():
		_city_ready = true
		_running = false
		_stats.ready_ms = Time.get_ticks_msec() - _started_ms
		set_process(false)
		finished.emit()
	return _city_ready


## Runs `step` until it is done; for tests and tools, never for the game.
func build_blocking(timeout_s: float) -> bool:
	var deadline := Time.get_ticks_msec() + int(timeout_s * 1000.0)
	while not step(20.0):
		if not _running:
			return false
		OS.delay_msec(2)
		if Time.get_ticks_msec() > deadline:
			return false
	return true


func is_ready() -> bool:
	return _city_ready


func is_running() -> bool:
	return _running


func is_cancelled() -> bool:
	return _cancelled


## True when loading ended without a city (the glb could not be read).
func has_failed() -> bool:
	return _worker != null and _worker.error != ""


## 0 to 1 towards `is_ready`; it never goes down. While the thread works its duration
## is unknown, so the bar creeps towards 0.6 with time; hanging the meshes is the rest.
func ready_progress() -> float:
	if _city_ready:
		return 1.0
	var value := 0.0
	if _root == null:
		var seconds := (Time.get_ticks_msec() - _started_ms) / 1000.0
		value = 0.02 + 0.58 * (1.0 - exp(-seconds / 3.0))
	elif _total > 0:
		value = 0.6 + 0.39 * float(_adopted) / float(_total)
	_high = maxf(_high, minf(value, 0.99))
	return _high


func stats() -> Dictionary:
	return _stats.duplicate()


## The meshes that hang under this node, for tests and measurements.
func mesh_instances() -> Array:
	var found: Array = []
	if _root != null:
		_collect(_root, found)
	return found


func _collect(node: Node, into: Array) -> void:
	if node is MeshInstance3D:
		into.append(node)
	for child in node.get_children():
		_collect(child, into)


## The city has its own pavement at the height of the road of the simulation; the road is drawn
## a few centimetres lower so that the two do not flicker where they overlap. Only the drawing moves.
func lower_road(road: MeshInstance3D) -> void:
	var mesh := road.mesh as ArrayMesh
	if mesh == null:
		return
	for index in mesh.get_surface_count():
		var material := mesh.surface_get_material(index) as BaseMaterial3D
		if material != null:
			material.grow = true
			material.grow_amount = -ROAD_LOWERING


## Hides the ground of the simulation, which the plain ground of the city replaces.
func cover_ground(stage_root: Node3D) -> void:
	var ground := stage_root.get_node_or_null("Ground")
	if ground != null:
		ground.visible = false


func _add_ground(height: float) -> void:
	var plane := PlaneMesh.new()
	plane.size = Vector2(GROUND_SIZE, GROUND_SIZE)
	var material := StandardMaterial3D.new()
	material.albedo_color = GROUND_COLOR
	material.roughness = 1.0
	var instance := MeshInstance3D.new()
	instance.name = "CityGround"
	instance.mesh = plane
	instance.material_override = material
	instance.position = Vector3(0.0, height - GROUND_DEPTH, 0.0)
	instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(instance)


# --- Hanging the scene -------------------------------------------------------------


## The scene of the worker becomes the root of this node; its meshes are then moved
## into the tree a few at a time (`_adopt`).
func _take_scene() -> void:
	var scene := _worker.take_scene()
	_stats.parse_ms = _worker.parse_ms
	_stats.generate_ms = _worker.generate_ms
	_root = scene as Node3D
	if _root == null:
		_running = false
		return
	_root.name = "City"
	# The generated scene wraps the glTF root, which carries the Z-up to Y-up rotation (the
	# basis of the road meshes); the pieces hang below it.
	_holder = _root
	while _holder.get_child_count() == 1 and not (_holder.get_child(0) is MeshInstance3D):
		_holder = _holder.get_child(0)
	var kept: Array = []
	var materials := {}
	var textures := {}
	for node: Node in _holder.get_children():
		_stats.nodes += 1
		if not _keep(node):
			_stats.dropped += 1
			_holder.remove_child(node)
			node.free()
			continue
		kept.append(node)
	for node: Node in kept:
		_holder.remove_child(node)
		_unown(node)
		for instance: MeshInstance3D in _instances_of(node):
			_stats.meshes += 1
			var mesh := instance.mesh
			if mesh == null:
				continue
			_stats.surfaces += mesh.get_surface_count()
			_stats.vertices += _vertex_count(mesh)
			for index in mesh.get_surface_count():
				var material := mesh.surface_get_material(index) as BaseMaterial3D
				if material == null:
					continue
				if _info.get("packed", false):
					# The tint is in the vertex colours, sRGB encoded (city_pack.py).
					material.vertex_color_use_as_albedo = true
					material.vertex_color_is_srgb = true
				if not materials.has(material):
					materials[material] = true
					for slot in [BaseMaterial3D.TEXTURE_ALBEDO, BaseMaterial3D.TEXTURE_NORMAL, BaseMaterial3D.TEXTURE_ORM]:
						var texture := material.get_texture(slot)
						if texture != null:
							textures[texture] = true
	_stats.materials = materials.size()
	_stats.textures = textures.size()
	_queue = kept
	_total = kept.size()
	_adopted = 0
	add_child(_root)
	_root.visible = true


## Nodes made by the importer belong to its scene root; they move to the tree piece by piece.
func _unown(node: Node) -> void:
	node.owner = null
	for child in node.get_children():
		_unown(child)


func _instances_of(node: Node) -> Array:
	var found: Array = []
	_collect(node, found)
	return found


func _vertex_count(mesh: Mesh) -> int:
	var total := 0
	for index in mesh.get_surface_count():
		var arrays := mesh.surface_get_arrays(index)
		if not arrays.is_empty() and arrays[Mesh.ARRAY_VERTEX] != null:
			total += arrays[Mesh.ARRAY_VERTEX].size()
	return total


## An unpacked city still has OSM2World's roads, junctions and markings: they overlap
## the road of the simulation and are not drawn. A packed one has none.
func _keep(node: Node) -> bool:
	if _info.get("packed", false):
		return true
	if node.name.begins_with(ROAD_NODE_PREFIX):
		return false
	for instance: MeshInstance3D in _instances_of(node):
		if instance.mesh == null or instance.mesh.get_surface_count() == 0:
			continue
		var material := instance.mesh.surface_get_material(0)
		if material != null:
			for prefix: String in ROAD_MATERIAL_PREFIXES:
				if material.resource_name.begins_with(prefix):
					return false
	return true


## Hangs one piece of the city: the root of the scene is already in the tree, so this moves
## the node under it and sets how it is drawn (kind, shadows, distance culling).
func _adopt(node: Node) -> void:
	# city_pack.py names a piece "<kind> <cell x>,<cell y>".
	var kind := "buildings"
	for known: String in KINDS:
		if node.name.begins_with(known):
			kind = known
	var settings: Dictionary = KINDS.get(kind, KINDS.buildings)
	for instance: MeshInstance3D in _instances_of(node):
		instance.cast_shadow = (
			GeometryInstance3D.SHADOW_CASTING_SETTING_ON if settings.shadow
			else GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		)
		if settings.range > 0.0:
			instance.visibility_range_end = settings.range
			instance.visibility_range_end_margin = 20.0
			instance.visibility_range_fade_mode = GeometryInstance3D.VISIBILITY_RANGE_FADE_DISABLED
	_holder.add_child(node)
