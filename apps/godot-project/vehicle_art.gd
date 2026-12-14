extends "res://art_loader.gd"
## Presentation only: the real CARLA vehicle meshes of an optional local-only
## vehicle package (`vehicles*.carsymart`, docs/ART_PACKAGE.md, "Vehicle package",
## H3-13) in place of the box placeholders. The simulation never sees it: no
## collision, no physics, nothing it draws feeds back.
##
## It is the map loader with another kind of work: the same decoders, materials,
## texture threads, frame budget and loading-screen contract (`is_ready`,
## `ready_progress`, `stats`, `frame_budget_ms`), but the unit is a vehicle model,
## not a group of placements, and models are built on request (the vehicle of the
## player, and a small palette for the traffic) instead of the whole package.
## Every model is built once: a body `ArrayMesh` and one `ArrayMesh` per wheel
## (one surface per material slot, the materials shared), which the player's car
## and the traffic's `MultiMesh`es then share instead of copying per vehicle.
##
## The package is restricted and local: never exported, never shown on screen
## (the credit and the notice go to the log and to the credits screen), and the
## manufacturers' brands are not named anywhere in the interface.

const ENV_VEHICLE_PACKAGE := "CARSYM_VEHICLE_ART_PACKAGE"
const CLI_VEHICLE_PACKAGE := "--vehicle-art-package="
const VEHICLES_FILE := "vehicles.carsymart"
## Models the traffic draws from: four-wheeled vehicles spread over the lengths.
const TRAFFIC_MODELS := 6

## Vehicle id -> the record of `ArtPackage.vehicles()`.
var _vehicles := {}
## Vehicle id -> the built model (see `model`).
var _models := {}
var _asked := {}
var _failed := false


## The vehicle package of this machine, or an empty string: the environment
## variable (when it is set and the file is missing there is none), the command
## line (`-- --vehicle-art-package=PATH`), the data directory of the player, and,
## in a checkout, `data/raw`. Without an exact `vehicles.carsymart` in a directory,
## the largest `vehicles*.carsymart` of it that is not a development sample.
static func find_vehicle_package() -> String:
	var given := OS.get_environment(ENV_VEHICLE_PACKAGE)
	if given.is_empty():
		for argument in OS.get_cmdline_user_args():
			if argument.begins_with(CLI_VEHICLE_PACKAGE):
				given = argument.trim_prefix(CLI_VEHICLE_PACKAGE)
	if not given.is_empty():
		return given if FileAccess.file_exists(given) else ""
	var data := OS.get_environment("CARSYM_DATA_DIR")
	if data.is_empty():
		data = OS.get_data_dir().path_join("carsym")
	var folders := [
		data.path_join("art"),
		ProjectSettings.globalize_path("res://").path_join("../../data/raw/carla-content/art").simplify_path(),
	]
	for folder: String in folders:
		var exact := folder.path_join(VEHICLES_FILE)
		if FileAccess.file_exists(exact):
			return exact
		var best := ""
		var best_size := -1
		for file in (DirAccess.get_files_at(folder) if DirAccess.dir_exists_absolute(folder) else PackedStringArray()):
			if file.begins_with("vehicles") and file.ends_with(EXTENSION) and not ("dev" in file):
				var size := _file_size(folder.path_join(file))
				if size > best_size:
					best = folder.path_join(file)
					best_size = size
		if not best.is_empty():
			return best
	return ""


static func _file_size(path: String) -> int:
	var file := FileAccess.open(path, FileAccess.READ)
	return file.get_length() if file != null else 0


## Opens the package; the same dictionary as `ArtPackage.open`, and an error for
## a package that is not a vehicle package.
func open(path: String) -> Dictionary:
	var opened := super.open(path)
	if opened.ok and opened.kind != "vehicles":
		package.close()
		return {"ok": false, "error": "el paquete no es de vehículos"}
	if opened.ok:
		_vehicles.clear()
		for vehicle: Dictionary in package.vehicles():
			_vehicles[vehicle.id] = vehicle
	return opened


## The credit and the notice, for the log only (never drawn on screen).
func log_text() -> String:
	return "%s | %s" % [CREDITS, Credits.VEHICLE_NOTICE]


## Prepares the work (no model yet): `request` says which ones.
func begin(wanted_quality: String, overrides: Dictionary = {}) -> void:
	assert(package.is_open() and QUALITIES.has(wanted_quality))
	quality = wanted_quality
	_config = QUALITIES[quality].duplicate()
	_config.merge(overrides, true)
	_started_ms = Time.get_ticks_msec()
	print("vehicle art: %s (quality %s)" % [log_text(), quality])
	_worker = Worker.new()
	_worker.path = _path
	_worker.compress = _config.compress
	_worker.swap_red_blue = swap_red_blue
	_cancelled = false
	_failed = false
	# Everything asked for is wanted before the loading screen goes: all textures are "near".
	_building_near = true
	_running = false
	_done = false
	_art_ready = false


func has_failed() -> bool:
	return _failed


## Ready once every model asked for is built and its textures are there (and also
## when nothing was asked for, so that the loading screen never waits for nothing).
func is_ready() -> bool:
	return _art_ready or (not _running and not _cancelled and _next_group >= _groups.size() and _queue.is_empty())


## Asks for models by vehicle id. Unknown ids are ignored (and counted by `unknown`).
## New work restarts the loader: it is ready again once the new models are built
## and their textures are there. True when something new was asked.
func request(ids: Array) -> bool:
	var added := false
	for id: String in ids:
		if _asked.has(id) or not _vehicles.has(id):
			continue
		_asked[id] = true
		_groups.append({"vehicle": id, "distance": 0.0, "count": 1})
		added = true
	if added and not _cancelled:
		_done = false
		_art_ready = false
		_ready_high = 0.0
		_running = true
		set_process(true)
	return added


func vehicle_ids() -> Array:
	return _vehicles.keys()


func has_vehicle(id: String) -> bool:
	return _vehicles.has(id)


## True when the model of `id` is built (its textures may still be arriving; a
## surface shows its flat colour until its texture is there).
func has_model(id: String) -> bool:
	return _models.has(id)


## { id, wheel_count, size (length, height, width), body: ArrayMesh, contact (the
## lowest point of the tyres, in the vehicle frame), wheelbase, wheels: [{ role, mesh: ArrayMesh,
## position, radius, width, steered }] }, in Godot's frame (+X forward, +Y up, -Z left).
func model(id: String) -> Dictionary:
	return _models.get(id, {})


## The models still waiting for a mesh or a texture.
func pending_models() -> int:
	return _groups.size() - _next_group


## The four-wheeled vehicle whose size is closest to `size` (length, height, width;
## a height of 0 or less is not compared), among `candidates` (all by default).
## Within a few percent of the best score the pick is spread by `salt`, so that
## traffic of one size is not all one model; the order is by id, so it is stable.
func best_match(size: Vector3, salt: int = 0, candidates: Array = []) -> String:
	var pool := candidates if not candidates.is_empty() else four_wheeled()
	var scored := []
	for id: String in pool:
		var vehicle: Dictionary = _vehicles[id]
		var other: Vector3 = vehicle.size
		var score := absf(other.x - size.x) / size.x + absf(other.z - size.z) / size.z
		if size.y > 0.0:
			score += absf(other.y - size.y) / size.y
		scored.append([score, id])
	if scored.is_empty():
		return ""
	scored.sort()
	var close := []
	for entry: Array in scored:
		if entry[0] <= scored[0][0] + 0.06:
			close.append(entry[1])
	return close[posmod(salt, close.size())]


## The ids of the four-wheeled vehicles, sorted by id.
func four_wheeled() -> Array:
	var ids := []
	for id: String in _vehicles:
		if _vehicles[id].wheel_count == 4:
			ids.append(id)
	ids.sort()
	return ids


## The models the traffic draws from: `TRAFFIC_MODELS` four-wheeled vehicles,
## spread evenly over the lengths of the package, shortest first.
func traffic_palette() -> Array:
	var pool := four_wheeled()
	pool.sort_custom(func(a: String, b: String) -> bool:
		return _vehicles[a].size.x < _vehicles[b].size.x or (_vehicles[a].size.x == _vehicles[b].size.x and a < b))
	var palette := []
	if pool.size() <= TRAFFIC_MODELS:
		return pool
	for i in TRAFFIC_MODELS:
		palette.append(pool[roundi(float(i) * float(pool.size() - 1) / float(TRAFFIC_MODELS - 1))])
	return palette


## One model per "group" (see `request`): the body, then each wheel.
func _build_group(group: Dictionary) -> void:
	_building_near = true
	var id: String = group.vehicle
	var vehicle: Dictionary = _vehicles[id]
	var body := _part(vehicle.body)
	if body == null:
		push_warning("vehicle art: the body of a vehicle did not build")
		return
	var wheels := []
	var contact := 1.0e9
	var front := -1.0e9
	var rear := 1.0e9
	for wheel: Dictionary in vehicle.wheels:
		var mesh := _part(wheel.mesh)
		if mesh == null:
			push_warning("vehicle art: a wheel did not build")
			return
		contact = minf(contact, wheel.position.y - wheel.radius)
		front = maxf(front, wheel.position.x)
		rear = minf(rear, wheel.position.x)
		wheels.append({
			"role": wheel.role, "mesh": mesh, "position": wheel.position, "radius": wheel.radius,
			"width": wheel.width, "steered": wheel.steered and wheel.role.begins_with("F"),
		})
	_models[id] = {
		"id": id, "wheel_count": vehicle.wheel_count, "size": vehicle.size, "body": body,
		"wheels": wheels, "contact": contact, "wheelbase": front - rear,
	}
	_built.append({"vehicle": id, "wheels": wheels.size()})
	_stats.groups += 1


func _part(mesh_id: String) -> ArrayMesh:
	return _mesh_for({"mesh": mesh_id, "mirrored": false, "overrides": PackedStringArray()})
