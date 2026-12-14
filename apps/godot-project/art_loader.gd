extends Node3D
## Presentation only: draws the placed meshes of an optional art package
## (`.carsymart`, see docs/ART_PACKAGE.md, "Godot loader") over the road of the
## simulation. The simulation never sees it: no collision, no physics, and the
## road stays the drivable surface. Nothing here runs unless the player asks.
##
## The work is split so that the UI never waits: the placements are grouped by
## Rust (`ArtPackage.groups`), the meshes are built here a few at a time within a
## time budget per frame, and the PNG textures are decoded, shrunk and given
## mipmaps on worker threads and attached to their materials when they arrive.

signal finished

## Textures and groups count as "ready" (what the loading screen waits for) once
## every mesh group is built and every texture wanted by a group whose cell lies
## within this many metres of the centre has arrived. The rest keeps streaming.
const NEAR_RADIUS := 120.0

## Where the package may be, in this order: the environment variable, the
## command line (`-- --art-package=PATH`), the data directory of the player and,
## in a checkout, `data/raw`.
const ENV_PACKAGE := "CARSYM_ART_PACKAGE"
const ENV_RADIUS := "CARSYM_ART_RADIUS"
const CLI_PACKAGE := "--art-package="
const EXTENSION := ".carsymart"

## What the log says when the art is loaded (never shown on screen).
const Credits := preload("res://credits.gd")
const CREDITS := Credits.CARLA
const NOTICE := Credits.ART_NOTICE

## Per quality: radius around the spawn point in metres (0 for the whole map),
## the longest side of a texture, which texture slots are read, the budget of
## decoded texture memory and whether the meshes cast shadows.
const QUALITIES := {
	"low": {
		"radius": 150.0, "max_texture": 256, "full_slots": false,
		"budget_mib": 64, "shadows": false, "compress": true,
	},
	"full": {
		"radius": 400.0, "max_texture": 1024, "full_slots": true,
		"budget_mib": 256, "shadows": true, "compress": true,
	},
}
## Side of the squares that split a group of instances, so that far ones can be culled.
const CELL := 128.0
## Time a frame may spend on building meshes and textures.
const FRAME_BUDGET_MS := 5.0
## Texture decoders running at once (each holds a decoded image): most cores,
## but always a few left for the game, and never more than four.
static var MAX_DECODERS := (
	OS.get_environment("CARSYM_ART_THREADS").to_int() if OS.get_environment("CARSYM_ART_THREADS").to_int() > 0
	else clampi(OS.get_processor_count() - 2, 2, 4)
)
const GREY := Color(0.62, 0.62, 0.60)
const GROUND_COLOR := Color(0.33, 0.36, 0.29)
## How far the road of the simulation is drawn below the road of the art, in metres.
const ROAD_LOWERING := 0.05
## The PNGs of a `.carsymart` hold their red and blue channels the wrong way round (measured on
## Town05, docs/CITY_VISUALS.md, "Channel order": the 120 normal maps average R 244, G 127, B 133, the
## ORM maps R 60, G 160, B 227, and 64 of 141 colour textures are blue-dominant against 11 warm ones),
## so the loader swaps them back until the extractor writes them right. `CARSYM_ART_SWAP_RB=0` turns
## the swap off for a package that no longer needs it.
static var swap_red_blue := OS.get_environment("CARSYM_ART_SWAP_RB") != "0"

## What the texture threads run. It is not the node: a thread that runs a method
## of an object keeps that object locked (it "can't be freed") for as long as the
## call lasts, which made leaving the menu while loading fail. Everything the
## threads share lives here, behind its mutex.
class Worker:
	extends RefCounted

	var path := ""
	var compress := true
	var swap_red_blue := true
	var cancelled := false
	var mutex := Mutex.new()
	var decoded: Array = []

	## Worker thread: only files and images here, nothing of the scene tree.
	func decode(job: Dictionary) -> void:
		var began := Time.get_ticks_usec()
		var image: Image = null
		var file := FileAccess.open(path, FileAccess.READ)
		if file != null and not cancelled:
			file.seek(job.offset)
			var bytes := file.get_buffer(job.size)
			var loaded := Image.new()
			if not cancelled and loaded.load_png_from_buffer(bytes) == OK and loaded.get_width() > 0:
				image = loaded
				var width := image.get_width()
				var height := image.get_height()
				var side := maxi(width, height)
				if side > job.max_side and not cancelled:
					var shrink := float(job.max_side) / float(side)
					image.resize(maxi(1, roundi(width * shrink)), maxi(1, roundi(height * shrink)), Image.INTERPOLATE_TRILINEAR)
				if swap_red_blue and not cancelled:
					_swap_red_blue(image)
				if not cancelled:
					image.generate_mipmaps()
				if compress and not cancelled:
					# Block compression is a quarter to an eighth of the memory. When this
					# build cannot do it, the image stays as it is.
					image.compress(Image.COMPRESS_S3TC, Image.COMPRESS_SOURCE_NORMAL if job.normal else Image.COMPRESS_SOURCE_GENERIC)
		mutex.lock()
		decoded.append({
			"serial": job.serial, "key": job.key, "image": image, "estimate": job.estimate,
			"ms": (Time.get_ticks_usec() - began) / 1000.0,
		})
		mutex.unlock()


	## Red and blue change places (after the shrink, so that a 1024 px texture costs about 90 ms and a
	## 256 px one 6 ms). Grey images have nothing to swap.
	static func _swap_red_blue(image: Image) -> void:
		if image.get_format() != Image.FORMAT_RGB8 and image.get_format() != Image.FORMAT_RGBA8:
			if image.get_format() == Image.FORMAT_L8 or image.get_format() == Image.FORMAT_LA8:
				return
			image.convert(Image.FORMAT_RGBA8)
		var step := 4 if image.get_format() == Image.FORMAT_RGBA8 else 3
		var bytes := image.get_data()
		for i in range(0, bytes.size() - 2, step):
			var red := bytes[i]
			bytes[i] = bytes[i + 2]
			bytes[i + 2] = red
		image.set_data(image.get_width(), image.get_height(), false, image.get_format(), bytes)


var package := ArtPackage.new()
var quality := "low"
## Time a frame may spend on the work; the game raises it while its loading screen is up.
var frame_budget_ms := FRAME_BUDGET_MS
## Decoders running at once.
var max_decoders := MAX_DECODERS

var _path := ""
var _info := {}
var _materials := {}
var _textures := {}
var _groups: Array = []
var _next_group := 0
var _meshes := {}
## What was handed to the renderer, for tests (the headless renderer keeps nothing).
var _built: Array = []
var _material_cache := {}
## Texture request key -> the [material, property] pairs waiting for it.
var _waiting := {}
var _requested := {}
var _resolved := {}
var _ready_textures := {}
var _queue: Array = []
var _in_flight := 0
var _worker: Worker
var _threads := {}
var _serial := 0
var _texture_bytes := 0
var _started_ms := 0
var _done := false
var _running := false
var _cancelled := false
## Ready: every group built and the near textures there (see NEAR_RADIUS).
var _art_ready := false
var _near_keys := {}
var _near_resolved := 0
var _building_near := false
var _ready_high := 0.0
var _config := {}
var _stats := {
	"groups": 0, "instances": 0, "meshes": 0, "surfaces": 0, "materials": 0,
	"textures_requested": 0, "textures_loaded": 0, "textures_failed": 0,
	"textures_skipped": 0, "texture_bytes": 0, "load_ms": 0, "ready_ms": 0, "build_ms": 0,
	"main_mesh_ms": 0.0, "main_texture_ms": 0.0, "worker_ms": 0.0, "worst_step_ms": 0.0,
}


## The package of `map_id` that this machine has, or an empty string. A path given
## by the environment or the command line is the only candidate when it is set.
static func find_package(map_id: String) -> String:
	var given := OS.get_environment(ENV_PACKAGE)
	if given.is_empty():
		for argument in OS.get_cmdline_user_args():
			if argument.begins_with(CLI_PACKAGE):
				given = argument.trim_prefix(CLI_PACKAGE)
	if not given.is_empty():
		return given if FileAccess.file_exists(given) else ""
	var data := OS.get_environment("CARSYM_DATA_DIR")
	if data.is_empty():
		data = OS.get_data_dir().path_join("carsym")
	var candidates := [
		data.path_join("art").path_join(map_id + EXTENSION),
		ProjectSettings.globalize_path("res://").path_join("../../data/raw/carla-content/art")
		.path_join(map_id + EXTENSION).simplify_path(),
	]
	for candidate: String in candidates:
		if FileAccess.file_exists(candidate):
			return candidate
	return ""


## Opens the package; the same dictionary as `ArtPackage.open`.
func open(path: String) -> Dictionary:
	var opened := package.open(path)
	if opened.ok:
		_path = path
		_info = opened
		_materials = package.materials()
		_textures = package.textures()
	return opened


func info() -> Dictionary:
	return _info


## Starts building the art around `center` (simulation frame X and Y, metres).
## `ground_height` is the height of the ground of the simulation, in Godot's frame.
func start(wanted_quality: String, center: Vector2, ground_height: float, overrides: Dictionary = {}) -> void:
	assert(package.is_open() and QUALITIES.has(wanted_quality))
	quality = wanted_quality
	_config = QUALITIES[quality].duplicate()
	_config.merge(overrides, true)
	var radius: float = _config.radius
	var from_env := OS.get_environment(ENV_RADIUS)
	if from_env.is_valid_float():
		radius = from_env.to_float()
	_started_ms = Time.get_ticks_msec()
	print("art: %s (quality %s)" % [log_text(), quality])
	_groups = package.groups(center.x, center.y, radius if radius > 0.0 else -1.0, CELL)
	_next_group = 0
	_done = false
	_art_ready = false
	_cancelled = false
	_running = true
	_worker = Worker.new()
	_worker.path = _path
	_worker.compress = _config.compress
	_worker.swap_red_blue = swap_red_blue
	_stats.groups = _groups.size()
	for group: Dictionary in _groups:
		_stats.instances += group.count
	_add_ground(ground_height)
	set_process(true)


func _ready() -> void:
	set_process(_running)


## Leaving the scene ends the work (see `cancel`).
func _exit_tree() -> void:
	cancel()


## Stops the work for good: no new decoder starts, the running ones are told to
## stop and joined (they check between the steps of a texture, so it takes a
## fraction of a second at most), and what they produced is dropped. Safe to call
## twice, from `_process` and from `_exit_tree`; afterwards the node can be freed.
func cancel() -> void:
	_running = false
	_cancelled = true
	_queue.clear()
	if _worker != null:
		_worker.cancelled = true
	for thread: Thread in _threads.values():
		if thread.is_started():
			thread.wait_to_finish()
	_threads.clear()
	_in_flight = 0
	if _worker != null:
		_worker.mutex.lock()
		_worker.decoded.clear()
		_worker.mutex.unlock()
	set_process(false)


func _process(_delta: float) -> void:
	step(frame_budget_ms)


## Does a little of the work, at most about `budget_ms` of the main thread.
## True when everything has been built and every texture has arrived.
func step(budget_ms: float) -> bool:
	if _done or not _running:
		return _done
	var step_from := Time.get_ticks_usec()
	var limit := step_from + int(budget_ms * 1000.0)
	var collected_from := Time.get_ticks_usec()
	_collect_textures(limit)
	_stats.main_texture_ms += (Time.get_ticks_usec() - collected_from) / 1000.0
	var built_from := Time.get_ticks_usec()
	while _next_group < _groups.size() and Time.get_ticks_usec() < limit:
		_build_group(_groups[_next_group])
		_next_group += 1
	_stats.main_mesh_ms += (Time.get_ticks_usec() - built_from) / 1000.0
	_pump_decoders()
	_stats.worst_step_ms = maxf(_stats.worst_step_ms, (Time.get_ticks_usec() - step_from) / 1000.0)
	_stats.build_ms = Time.get_ticks_msec() - _started_ms
	if not _art_ready and _next_group >= _groups.size() and _near_resolved >= _near_keys.size():
		_art_ready = true
		_stats.ready_ms = Time.get_ticks_msec() - _started_ms
	if _next_group >= _groups.size() and _queue.is_empty() and _in_flight == 0 and _resolved.size() >= _requested.size():
		_done = true
		_running = false
		_stats.load_ms = Time.get_ticks_msec() - _started_ms
		_stats.texture_bytes = _texture_bytes
		set_process(false)
		finished.emit()
	return _done


## Runs `step` until it is done; for tests and tools, never for the game.
func build_blocking(timeout_s: float) -> bool:
	var deadline := Time.get_ticks_msec() + int(timeout_s * 1000.0)
	while not step(20.0):
		OS.delay_msec(2)
		if Time.get_ticks_msec() > deadline:
			return false
	return true


func is_done() -> bool:
	return _done


func is_running() -> bool:
	return _running


func is_cancelled() -> bool:
	return _cancelled


## True once every group is built and the textures near the centre are there; the
## game keeps its loading screen up until then.
func is_ready() -> bool:
	return _art_ready


## 0 to 1 towards `is_ready`: groups built plus near textures arrived. It never
## goes down (the near textures are only known as their groups are built) and is
## 1 only when `is_ready`.
func ready_progress() -> float:
	if _art_ready:
		return 1.0
	var total := _groups.size() + _near_keys.size()
	if total > 0:
		_ready_high = maxf(_ready_high, minf(float(_next_group + _near_resolved) / float(total), 0.99))
	return _ready_high


func built_groups() -> Array:
	return _built


func stats() -> Dictionary:
	var result := _stats.duplicate()
	result.texture_bytes = _texture_bytes
	return result


## 0 to 1: how much of the groups and the textures is done.
func progress() -> float:
	if _done:
		return 1.0
	var total := _groups.size() + _requested.size()
	if total == 0:
		return 0.0
	return float(_next_group + _resolved.size()) / float(total)


## The credit and the notice, for the log only: they are never drawn on screen
## (not in the menu, the loading screen or the HUD).
func log_text() -> String:
	return "%s | %s" % [CREDITS, NOTICE]


func quality_label() -> String:
	return "baja" if quality == "low" else "completa"


## The art has road and pavement meshes of its own at the height of the road of
## the simulation; the latter goes a few centimetres down so that the two do not
## flicker where they overlap. Only its drawing moves, never the road itself.
func lower_road(road: MeshInstance3D) -> void:
	var mesh := road.mesh as ArrayMesh
	if mesh == null:
		return
	for index in mesh.get_surface_count():
		var material := mesh.surface_get_material(index) as BaseMaterial3D
		if material != null:
			material.grow = true
			material.grow_amount = -ROAD_LOWERING


## Hides the ground of the simulation, which the ground of the art replaces.
func cover_ground(stage_root: Node3D) -> void:
	var ground := stage_root.get_node_or_null("Ground")
	if ground != null:
		ground.visible = false


# --- Ground ---------------------------------------------------------------


## A plain ground under the town: the package has no terrain.
func _add_ground(height: float) -> void:
	var low: Vector3 = _info.bounds_min
	var high: Vector3 = _info.bounds_max
	# Far enough that the camera never sees the edge of it.
	var margin := 1500.0
	var size := Vector2(high.x - low.x + 2.0 * margin, high.z - low.z + 2.0 * margin)
	var plane := PlaneMesh.new()
	plane.size = size
	var instance := MeshInstance3D.new()
	instance.name = "ArtGround"
	instance.mesh = plane
	instance.material_override = _ground_material()
	instance.position = Vector3((low.x + high.x) * 0.5, height, (low.z + high.z) * 0.5)
	instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(instance)


func _ground_material() -> StandardMaterial3D:
	var material := StandardMaterial3D.new()
	material.albedo_color = GROUND_COLOR
	material.roughness = 1.0
	return material


# --- Meshes ---------------------------------------------------------------


func _build_group(group: Dictionary) -> void:
	_building_near = group.distance <= NEAR_RADIUS
	var mesh := _mesh_for(group)
	if mesh == null:
		return
	var multi := MultiMesh.new()
	multi.transform_format = MultiMesh.TRANSFORM_3D
	multi.instance_count = group.count
	multi.mesh = mesh
	multi.buffer = group.transforms
	_built.append({"mesh": group.mesh, "mirrored": group.mirrored, "count": group.count, "transforms": group.transforms})
	var node := MultiMeshInstance3D.new()
	node.multimesh = multi
	if not _config.shadows:
		node.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(node)


## One ArrayMesh per mesh, winding and material overrides, shared by every cell.
func _mesh_for(group: Dictionary) -> ArrayMesh:
	var overrides: PackedStringArray = group.overrides
	var key := "%s|%s|%s" % [group.mesh, group.mirrored, ",".join(overrides)]
	if _meshes.has(key):
		return _meshes[key]
	var read := package.mesh_surfaces(group.mesh, group.mirrored)
	if not read.ok:
		push_warning("art: %s" % read.error)
		_meshes[key] = null
		return null
	var slots: PackedStringArray = read.slots
	var mesh := ArrayMesh.new()
	for surface: Dictionary in read.surfaces:
		var arrays := []
		arrays.resize(Mesh.ARRAY_MAX)
		arrays[Mesh.ARRAY_VERTEX] = surface.vertices
		if not surface.normals.is_empty():
			arrays[Mesh.ARRAY_NORMAL] = surface.normals
		if not surface.uvs.is_empty():
			arrays[Mesh.ARRAY_TEX_UV] = surface.uvs
		if not surface.tangents.is_empty():
			arrays[Mesh.ARRAY_TANGENT] = surface.tangents
		arrays[Mesh.ARRAY_INDEX] = surface.indices
		mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
		var slot: int = surface.slot
		var material_id := ""
		if slot < overrides.size() and not overrides[slot].is_empty():
			material_id = overrides[slot]
		elif slot < slots.size():
			material_id = slots[slot]
		mesh.surface_set_material(mesh.get_surface_count() - 1, _material(material_id))
		_stats.surfaces += 1
	_meshes[key] = mesh
	_stats.meshes += 1
	return mesh


# --- Materials --------------------------------------------------------------


## A null slot, or one the package does not describe, is neutral grey.
func _material(id: String) -> BaseMaterial3D:
	if _material_cache.has(id):
		return _material_cache[id]
	var info: Dictionary = _materials.get(id, {})
	var slots: Dictionary = info.get("textures", {})
	var packed: bool = _config.full_slots and slots.has("orm")
	var material: BaseMaterial3D = ORMMaterial3D.new() if packed else StandardMaterial3D.new()
	if info.is_empty():
		material.albedo_color = GREY
		material.roughness = 0.9
		_material_cache[id] = material
		return material
	var color: Color = info.color
	material.albedo_color = color if slots.has("base_color") else color * GREY
	material.texture_filter = BaseMaterial3D.TEXTURE_FILTER_LINEAR_WITH_MIPMAPS_ANISOTROPIC
	if not packed:
		material.roughness = info.roughness if info.roughness >= 0.0 else 0.85
		material.metallic = maxf(info.metallic, 0.0)
	if info.two_sided:
		material.cull_mode = BaseMaterial3D.CULL_DISABLED
	match info.blend_mode:
		"masked":
			material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA_SCISSOR
			material.alpha_scissor_threshold = 0.5
		"translucent":
			material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
		"additive":
			material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
			material.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
		"modulate":
			material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
			material.blend_mode = BaseMaterial3D.BLEND_MODE_MUL
	# The slots to read: the base colour always, the rest only at full quality.
	_want(material, slots, "base_color", "albedo_texture")
	if _config.full_slots:
		if packed:
			_want(material, slots, "orm", "orm_texture")
		if slots.has("normal"):
			# Unreal's normal maps point green down; the tangents of the meshes
			# are made for that (see docs/ART_PACKAGE.md), so no pixel is changed.
			material.normal_enabled = true
			_want(material, slots, "normal", "normal_texture")
		if slots.has("emissive"):
			material.emission_enabled = true
			material.emission = Color.WHITE
			_want(material, slots, "emissive", "emission_texture")
	_material_cache[id] = material
	_stats.materials += 1
	return material


## Asks for the texture of `slot` and sets `property` when it is there.
func _want(material: BaseMaterial3D, slots: Dictionary, slot: String, property: String) -> void:
	if not slots.has(slot):
		return
	var id: String = slots[slot]
	var key := id
	if _requested.has(key):
		if _ready_textures.has(key):
			material.set(property, _ready_textures[key])
		elif not _resolved.has(key):
			_waiting[key].append([material, property])
		return
	_requested[key] = true
	if _building_near:
		_near_keys[key] = true
	_waiting[key] = [[material, property]]
	_stats.textures_requested += 1
	_queue.append({"key": key, "id": id, "normal": property == "normal_texture"})


## Gives the texture to every material that was waiting for it.
func _resolve(key: String, texture: Texture2D) -> void:
	_resolved[key] = true
	if _near_keys.has(key):
		_near_resolved += 1
	if texture != null:
		_ready_textures[key] = texture
		for entry: Array in _waiting[key]:
			var material: BaseMaterial3D = entry[0]
			material.set(entry[1], texture)
	_waiting[key] = []


# --- Textures ---------------------------------------------------------------


func _pump_decoders() -> void:
	var budget_bytes: int = _config.budget_mib * 1048576
	while _in_flight < max_decoders and not _queue.is_empty():
		var job: Dictionary = _queue.pop_front()
		var info: Dictionary = _textures.get(job.id, {})
		if info.is_empty() or _texture_bytes >= budget_bytes:
			# Over the budget (or unknown): the material keeps its flat colour.
			_stats.textures_skipped += 1
			_resolve(job.key, null)
			continue
		job.offset = info.offset
		job.size = info.size
		job.max_side = _config.max_texture
		job.estimate = _estimate(info, job.max_side)
		_texture_bytes += job.estimate
		_in_flight += 1
		# Plain threads, not the engine's pool: compressing an image splits its own
		# work over that pool, and a pool task that waits for it could stall.
		job.serial = _serial
		var thread := Thread.new()
		_threads[_serial] = thread
		_serial += 1
		thread.start(_worker.decode.bind(job), Thread.PRIORITY_LOW)


## What a texture will take once shrunk, with mipmaps and block compression
## (about one byte per pixel); corrected to the real size when it arrives.
func _estimate(info: Dictionary, max_side: int) -> int:
	var side := mini(maxi(info.width, info.height), max_side)
	return int(side * side * 4 / 3)


## Main thread: turns finished images into textures, within the time limit.
func _collect_textures(limit_usec: int) -> void:
	while Time.get_ticks_usec() < limit_usec:
		_worker.mutex.lock()
		var result: Variant = _worker.decoded.pop_front()
		_worker.mutex.unlock()
		if result == null:
			return
		_in_flight -= 1
		_threads[result.serial].wait_to_finish()
		_threads.erase(result.serial)
		var key: String = result.key
		var image: Image = result.image
		_stats.worker_ms += result.ms
		_texture_bytes -= result.estimate
		if image != null:
			_texture_bytes += image.get_data_size()
		if image == null:
			_stats.textures_failed += 1
			_resolve(key, null)
			continue
		_stats.textures_loaded += 1
		_resolve(key, ImageTexture.create_from_image(image))
