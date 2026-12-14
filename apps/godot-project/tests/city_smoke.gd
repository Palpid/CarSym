extends SceneTree
## Headless test of the city node (docs/CITY_VISUALS.md, "Godot node") against tiny
## synthetic glb files and map packages built by `city_fixture.gd`: it finds, checks,
## loads and aligns a city, refuses one that is in another frame, drops OSM2World's roads,
## frees safely while loading, and in the game offers the option only for cities that
## exist and line up, keeps the loading screen honest and leaves the drive byte-identical.
##
## Run through ci/godot-smoke.sh (SMOKE_PACKAGE and CARSYM_DATA_DIR set: the data directory
## is a scratch one) or alone with those variables set.

const Fixture := preload("res://tests/city_fixture.gd")
const City := preload("res://city_visuals.gd")
const DT := 1.0 / 60.0
const MAP := "hill-geo"

var failed := 0
var _data := ""


func _initialize() -> void:
	await process_frame
	_data = OS.get_environment("CARSYM_DATA_DIR")
	if _data.is_empty():
		push_error("FAIL CARSYM_DATA_DIR must name a scratch directory")
		quit(1)
		return
	_static_checks()
	await _loader_checks()
	await _free_while_loading()
	await _game_checks()
	if failed == 0:
		print("CITY SMOKE OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _city_file(preset: String, map := MAP) -> String:
	return _data.path_join("city").path_join("%s-%s.glb" % [map, preset])


func _objects() -> int:
	return int(Performance.get_monitor(Performance.OBJECT_COUNT))


## Reading a glb header, the map origin and the frame comparison; no scene involved.
func _static_checks() -> void:
	var path := _data.path_join("scratch-city.glb")
	check(Fixture.write(path, Fixture.packed()), "wrote a packed glb")
	var header := City.read_header(path)
	check(header.ok and header.packed and header.preset == "cc0", "a packed city is read as such: " + str(header))
	check(header.origin.is_equal_approx(Fixture.ORIGIN), "the frame origin the converter recorded: " + str(header.origin))
	Fixture.write(path, Fixture.unpacked())
	header = City.read_header(path)
	check(header.ok and not header.packed and header.preset == "cc0", "an unpacked one too (preset from the name)")
	var named := _data.path_join("x-local-carla.glb")
	Fixture.write(named, Fixture.unpacked())
	check(City.read_header(named).preset == "local-carla", "the preset of an unpacked glb comes from its file name")
	# Garbage and files that are not a city of CarSym.
	Fixture.write(path, "not a glb at all, just text".to_utf8_buffer())
	check(not City.read_header(path).ok, "text is not a glb")
	# A glb whose scene does not record a frame (some other converter's output).
	Fixture.write(path, Fixture.glb([Fixture.box("", "M", Vector3.ZERO, Vector3.ONE)], Vector2.ZERO, {}, "other_thing"))
	var refused := City.read_header(path)
	check(not refused.ok and "origen" in refused.error, "a glb without a recorded frame origin is refused: " + refused.error)
	check(not City.read_header(_data.path_join("missing.glb")).ok, "a missing file is refused")
	DirAccess.remove_absolute(path)
	DirAccess.remove_absolute(named)

	# The origin of a map comes from the header of its OpenDRIVE inside the package.
	var package := _data.path_join("scratch-map.carsymmap")
	Fixture.write(package, Fixture.map_package("scratch", Fixture.ORIGIN))
	var origin := City.origin_from_package(package)
	check(origin.ok and origin.origin.is_equal_approx(Fixture.ORIGIN), "the map's origin is read from its map.xodr: " + str(origin))
	Fixture.write(package, Fixture.map_package("scratch", Vector2.INF))
	check(not City.origin_from_package(package).ok, "a map without a geoReference has no origin")
	check(not City.origin_from_package(_data.path_join("missing.carsymmap")).ok, "a missing package neither")
	DirAccess.remove_absolute(package)

	check(City.aligned(Fixture.ORIGIN, Fixture.ORIGIN), "the same origin is aligned")
	check(City.aligned(Fixture.ORIGIN, Fixture.ORIGIN + Vector2(1e-6, -1e-6)), "a tenth of a metre is still aligned")
	check(not City.aligned(Fixture.ORIGIN, Fixture.ORIGIN + Vector2(1e-4, 0.0)), "ten metres is not")
	check(not City.aligned(Fixture.ORIGIN, Fixture.ORIGIN + Vector2(0.0, 5e-5)), "nor four metres east")


func _loader() -> Node3D:
	var node: Node3D = City.new()
	root.add_child(node)
	node.set_process(false)
	return node


## Loads, aligns, filters, and counts, for a packed and an unpacked city.
func _loader_checks() -> void:
	var packed_path := _data.path_join("packed.glb")
	var unpacked_path := _data.path_join("unpacked-cc0.glb")
	Fixture.write(packed_path, Fixture.packed())
	Fixture.write(unpacked_path, Fixture.unpacked())

	var node := _loader()
	check(node.open(packed_path).ok and node.preset == "cc0", "opens the packed city")
	node.start(0.0)
	var last := -1.0
	var steps := 0
	while not node.step(5.0) and steps < 2000:
		OS.delay_msec(2)
		check(node.ready_progress() >= last, "progress never goes down")
		last = node.ready_progress()
		check(last < 1.0, "and is below 100 % until ready")
		steps += 1
	check(node.is_ready() and not node.is_running(), "the packed city is ready")
	check(is_equal_approx(node.ready_progress(), 1.0), "at 100 % when ready")
	var meshes: Array = node.mesh_instances()
	check(meshes.size() == 4, "four pieces hang in the scene: %d" % meshes.size())
	var stats: Dictionary = node.stats()
	check(stats.packed and stats.dropped == 0 and stats.meshes == 4, "statistics: " + str(stats))
	check(stats.materials == 4 and stats.surfaces == 4, "one surface and one material each: " + str(stats))
	# Alignment: the box at (20, 30, 10) metres east, north, up of the project frame is at x 20, y 10, z -30 in Godot.
	var found := false
	for instance: MeshInstance3D in meshes:
		if instance.name.begins_with("buildings 0"):
			var box := instance.global_transform * instance.get_aabb()
			check(box.get_center().is_equal_approx(Vector3(20.0, 10.0, -30.0)), "aligned with the road meshes' frame (X east, Y up, -Z north): " + str(box.get_center()))
			check(box.size.is_equal_approx(Vector3(10.0, 20.0, 10.0)), "and keeps its size: " + str(box.size))
			check(instance.cast_shadow == GeometryInstance3D.SHADOW_CASTING_SETTING_ON, "buildings cast shadows")
			found = true
		if instance.name.begins_with("props"):
			check(instance.cast_shadow == GeometryInstance3D.SHADOW_CASTING_SETTING_OFF and instance.visibility_range_end > 0.0, "props: no shadow, distance culled")
		if instance.name.begins_with("ground"):
			check(instance.cast_shadow == GeometryInstance3D.SHADOW_CASTING_SETTING_OFF, "ground: no shadow")
		for index in instance.mesh.get_surface_count():
			var material := instance.mesh.surface_get_material(index) as BaseMaterial3D
			check(material != null and material.vertex_color_use_as_albedo, "the tint is read from the vertex colours")
	check(found, "found the first building")
	check(node.find_children("*", "CollisionObject3D", true, false).is_empty(), "no collision object")
	check(node.find_children("*", "CollisionShape3D", true, false).is_empty(), "no collision shape")
	check(node.get_node_or_null("CityGround") != null, "a plain ground")
	node.queue_free()

	# An unpacked city: OSM2World's roads, junctions and markings are not drawn.
	node = _loader()
	check(node.open(unpacked_path).ok and not node.info().packed, "opens the unpacked city")
	node.start(0.0)
	check(node.build_blocking(20.0), "builds")
	stats = node.stats()
	check(stats.dropped == 3 and stats.meshes == 2, "the road, the asphalt and the marking are dropped: " + str(stats))
	for instance: MeshInstance3D in node.mesh_instances():
		check(not instance.name.begins_with("Road"), "no road node left: " + instance.name)
	node.queue_free()

	# Ground and sim ground: the plain ground lies below the lowered road drawing.
	node = _loader()
	node.open(packed_path)
	node.start(-0.01)
	check(node.get_node("CityGround").position.y < -0.01 - 0.05, "the city's ground is under the ground of the simulation")
	node.cancel()
	node.free()
	City.reap(true)
	DirAccess.remove_absolute(packed_path)
	DirAccess.remove_absolute(unpacked_path)


## The thread runs a RefCounted worker, so the node can be freed while it works; the thread is
## joined by `reap`, nothing is left behind and cancelling never waits for the glb.
func _free_while_loading() -> void:
	var path := _data.path_join("slow.glb")
	Fixture.write(path, Fixture.packed())
	await process_frame
	var before := _objects()
	for round_ in 5:
		var node := _loader()
		node.open(path)
		node.hold_ms = 400
		node.start(0.0)
		check(node.is_running(), "round %d: loading" % round_)
		var began := Time.get_ticks_usec()
		node.free()
		var ms := (Time.get_ticks_usec() - began) / 1000.0
		check(ms < 150.0, "round %d: freeing did not wait for the thread (%.1f ms)" % [round_, ms])
		check(City.orphan_count() >= 1, "round %d: the thread is left for `reap`" % round_)
		City.reap(true)
		check(City.orphan_count() == 0, "round %d: and reaped" % round_)
	await process_frame
	await process_frame
	check(_objects() <= before + 2, "no objects left behind: %d before, %d after" % [before, _objects()])

	# cancel twice, after the end, and `step` after a cancel.
	var node := _loader()
	node.open(path)
	node.start(0.0)
	check(node.build_blocking(20.0), "builds")
	node.cancel()
	node.cancel()
	check(node.is_ready(), "cancelling after the end changes nothing")
	node.free()
	node = _loader()
	node.open(path)
	node.hold_ms = 200
	node.start(0.0)
	node.cancel()
	check(node.is_cancelled() and not node.is_running() and not node.step(5.0), "a cancelled loader does no more work")
	check(not node.is_ready(), "and is never ready")
	node.free()
	City.reap(true)
	check(City.orphan_count() == 0, "nothing left to reap")
	DirAccess.remove_absolute(path)


# --- The game ----------------------------------------------------------------------


func _new_main() -> Node3D:
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	return main


func _start_city_drive(main: Node3D, preset: String) -> void:
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	main.menu.city_option.select(main.menu._city_ids.find(preset))
	main.menu.drive_button.pressed.emit()


func _press_menu_key(main: Node3D) -> void:
	Input.action_press("menu")
	main._process(DT)
	Input.action_release("menu")


func _game_checks() -> void:
	DirAccess.remove_absolute(_city_file("cc0"))
	DirAccess.remove_absolute(_city_file("local-carla"))
	# Two maps: one whose frame is Fixture.ORIGIN, and the plain hill, whose OpenDRIVE has no georeference.
	var geo := _data.path_join("hill-geo.carsymmap")
	Fixture.write(geo, Fixture.map_package(MAP, Fixture.ORIGIN))
	var main := _new_main()
	await process_frame
	var installed: Dictionary = main.bridge.install_map(geo)
	check(installed.ok, "installs the map with a georeference: " + str(installed))
	main._refresh_catalog(MAP)
	check(main.install_map(OS.get_environment("SMOKE_PACKAGE")), "and the plain hill")
	check(MAP in main.menu.map_ids(), "both are in the menu")

	# The option exists only for a map that has a city on disk, and only for the presets that exist.
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	check(not main.menu.city_visible() and main.menu.city_preset() == "off", "no city on disk: no option")
	Fixture.write(_city_file("cc0"), Fixture.packed(Fixture.ORIGIN, "cc0"))
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	check(main.menu.city_visible(), "a city on disk: the option shows")
	check(main.menu.city_option.item_count == 2 and main.menu.city_option.get_item_text(0) == "Desactivado" and main.menu.city_option.get_item_text(1) == "Estilo CC0", "only Desactivado and Estilo CC0")
	check(main.menu.city_preset() == "off", "off until the player chooses")
	Fixture.write(_city_file("local-carla"), Fixture.packed(Fixture.ORIGIN, "local-carla"))
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	check(main.menu.city_option.item_count == 3 and main.menu.city_option.get_item_text(2) == "Estilo CARLA (local)", "both presets once both exist")
	# Another map has none: the row goes away.
	main.menu.map_option.select(main.menu.map_ids().find("hill-junction"))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	check(not main.menu.city_visible(), "a map without a city has no option")

	await _check_refusal(main)
	await _check_loading(main)
	await _check_determinism(main)
	main.free()
	City.reap(true)
	DirAccess.remove_absolute(_city_file("cc0"))
	DirAccess.remove_absolute(_city_file("local-carla"))
	DirAccess.remove_absolute(geo)


## A city in another frame is not offered, and one that is forced anyway is refused when drawn:
## a log warning only, the drive goes on without it and nothing is said on screen.
func _check_refusal(main: Node3D) -> void:
	Fixture.write(_city_file("cc0"), Fixture.packed(Fixture.ORIGIN + Vector2(0.0, 0.001), "cc0"))
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	check(main.menu.city_option.item_count == 2, "the shifted cc0 city is not offered (only local-carla)")
	check(main.menu.city_option.get_item_text(1) == "Estilo CARLA (local)", "the aligned one is")
	var checked := City.check(_city_file("cc0"), MAP)
	check(not checked.ok and "otro marco" in checked.error, "check() refuses it: " + str(checked))
	# Forced through: the game's own check at drawing time.
	main.open_menu()
	main.menu.map_option.select(main.menu.map_ids().find(MAP))
	main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
	main._city_found = {"cc0": _city_file("cc0")}
	main._world = {"seed": 1, "map": {"package": MAP}, "vehicle": "sedan", "spawn": {"spawn_point": "salida"}}
	main._city_preset = "cc0"
	main.menu.visible = false
	check(main.reset(), "the drive starts")
	check(main.city() == null and not main.is_loading(), "the misaligned city is refused: no node, no loading screen")
	check("otro marco" in main.city_note(), "and the note says why: " + main.city_note())
	check(not ("marco" in main.hud_text() or "ciudad" in main.hud_text().to_lower()), "nothing on the HUD: " + main.hud_text())
	check(not ("marco" in main.loading_screen().texts()), "nor on the loading screen")
	# The same for a map whose frame cannot be known (no georeference).
	Fixture.write(_city_file("cc0", "hill-junction"), Fixture.packed(Fixture.ORIGIN))
	var plain := City.check(_city_file("cc0", "hill-junction"), "hill-junction")
	check(not plain.ok and "origen" in plain.error, "a map without an origin cannot be checked, so the city is refused: " + str(plain))
	DirAccess.remove_absolute(_city_file("cc0", "hill-junction"))
	main.open_menu()


## The loading screen of the city: its status, Esc and Cancel, the fallback, the ground, no credits on screen.
func _check_loading(main: Node3D) -> void:
	Fixture.write(_city_file("cc0"), Fixture.packed(Fixture.ORIGIN, "cc0"))
	var before := _objects()
	# Esc while the thread works.
	City.default_hold_ms = 600
	_start_city_drive(main, "cc0")
	var city: Node3D = main.city()
	check(city != null and main.is_loading() and main.loading_screen().visible, "loading, behind the screen")
	city.set_process(false)
	check(main.loading_screen().status_text().begins_with("Cargando edificios de"), "Spanish status: " + main.loading_screen().status_text())
	var tick: int = main.drive(0.0, 0.0, 0.0, 0.0).tick
	_press_menu_key(main)
	check(main.menu.visible and main.city() == null and not main.is_loading(), "Esc: the menu is back, no city")
	check("cancelada" in main.menu.status() and main.loading_report().result == "cancelled", "the menu says it was cancelled: " + main.menu.status())
	check(city.is_cancelled(), "the loader was cancelled")
	await process_frame
	check(not is_instance_valid(city), "and is freed, though its thread may still run")
	City.reap(true)
	check(City.orphan_count() == 0, "the thread was joined")

	# The Cancel button.
	_start_city_drive(main, "cc0")
	city = main.city()
	city.set_process(false)
	main.loading_screen().cancel_button().pressed.emit()
	main._process(DT)
	check(main.menu.visible and main.city() == null, "Cancel: the menu is back")
	City.reap(true)
	City.default_hold_ms = 0

	# A full load: progress never goes down, nothing credits on screen, the simulation is paused.
	_start_city_drive(main, "cc0")
	city = main.city()
	city.set_process(false)
	var screen: Control = main.loading_screen()
	tick = main.drive(0.0, 0.0, 0.0, 0.0).tick
	var last := -1.0
	var deadline := Time.get_ticks_msec() + 20000
	while not city.is_ready() and Time.get_ticks_msec() < deadline:
		city.step(5.0)
		OS.delay_msec(2)
		main._process(DT)
		check(city.ready_progress() >= last, "progress never goes down")
		last = city.ready_progress()
		if main.is_loading():
			check(" %" in screen.status_text() and screen.bar_value() <= 99.0, "a percentage below 100 while loading: " + screen.status_text())
	var text: String = screen.texts()
	check(not ("CARLA" in text or "OpenStreetMap" in text or "ODbL" in text or "OSM2World" in text or "local" in text), "no credit or notice on the loading screen: " + text)
	check(main.drive(0.0, 0.0, 0.0, 0.0).tick == tick, "the simulation did not move while loading")
	main._process(DT)
	check(not main.is_loading() and not screen.visible and main.loading_report().result == "ready", "ready: the screen goes away")
	check(is_equal_approx(city.frame_budget_ms, City.FRAME_BUDGET_MS), "and the loader goes back to its small budget")
	check(main.find_children("Ground", "MeshInstance3D", true, false).all(func(n: Node) -> bool: return not n.visible), "the simulation's plain ground is hidden under the city's")
	check(not ("ciudad" in main.hud_text().to_lower() or "OSM" in main.hud_text()), "the HUD stays clean: " + main.hud_text())
	# A reset keeps the city (no second load).
	main.reset()
	check(main.city() == city and not main.is_loading(), "a reset keeps what was built")
	main.open_menu()
	await process_frame
	await process_frame
	City.reap(true)
	check(_objects() <= before + 60, "no objects left behind by the menu round trips: %d before, %d after" % [before, _objects()])

	# A load that never ends gives up with a message and the drive goes on without the city.
	OS.set_environment("CARSYM_ART_TIMEOUT_S", "0.05")
	main.loading_message_ms = 1
	City.default_hold_ms = 3000
	_start_city_drive(main, "cc0")
	city = main.city()
	city.set_process(false)
	OS.delay_msec(120)
	main._process(DT)
	check(main.loading_report().get("result", "") == "timeout" and main.city() == null, "timed out: it gives up")
	check(main.loading_screen().message_text() != "" and main.loading_screen().visible, "the screen says so: " + main.loading_screen().message_text())
	check(main.city_note() != "" and "edificios" not in main.hud_text(), "the HUD stays clean")
	check(main.find_children("Ground", "MeshInstance3D", true, false).all(func(n: Node) -> bool: return n.visible), "the plain ground is back")
	OS.delay_msec(5)
	main._process(DT)
	check(not main.is_loading() and not main.loading_screen().visible, "then the screen goes and the drive is there")
	check(main.drive(DT, 1.0, 0.0, 0.0).ok, "and it drives")
	OS.set_environment("CARSYM_ART_TIMEOUT_S", "")
	main.loading_message_ms = 3000
	City.default_hold_ms = 0
	main.open_menu()
	City.reap(true)


## One recording with the city and one without are the same drive, byte for byte.
func _check_determinism(main: Node3D) -> void:
	var results := []
	for preset in ["off", "cc0"]:
		if preset == "off":
			main.open_menu()
			main.menu.map_option.select(main.menu.map_ids().find(MAP))
			main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
			main.menu.city_option.select(0)
			main.menu.drive_button.pressed.emit()
		else:
			_start_city_drive(main, "cc0")
		if main.city() != null:
			check(main.city().build_blocking(20.0), "builds")
			main._process(DT)
		check(not main.is_loading() and (preset == "off") == (main.city() == null), "driving, with the city exactly when asked")
		var last := {}
		for i in 180:
			last = main.drive(DT, 1.0 if i < 120 else 0.0, 0.0 if i < 120 else 0.5, 0.2 if i % 40 < 20 else -0.2)
		var saved: Dictionary = main.bridge.save_recording()
		check(saved.ok, "saved")
		results.append({"tick": last.tick, "position": main.car().position, "bytes": FileAccess.get_file_as_bytes(saved.path), "ticks": saved.ticks})
		main.open_menu()
		await process_frame
	check(results[0].tick == results[1].tick and results[0].position == results[1].position, "same tick and place with and without the city")
	check(results[0].ticks == results[1].ticks and results[0].bytes == results[1].bytes, "the recordings are the same bytes")
	City.reap(true)
