extends SceneTree
## The city node against a real city built by `ci/build-city.sh` (under data/raw/city/out/,
## git-ignored) and the real Eixample map: it is offered, its frame is the map's, it loads
## and covers the map. Prints SKIPPED when the machine has no built city (a clean checkout
## never does) or SMOKE_EIXAMPLE is not set. It also prints how long the packed and the
## unpacked glb take and how many meshes and materials each one leaves in the scene.

const City := preload("res://city_visuals.gd")
const DT := 1.0 / 60.0

var failed := 0


func _initialize() -> void:
	await process_frame
	await _run()
	if failed == 0:
		print("CITY REAL OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _run() -> void:
	var package := OS.get_environment("SMOKE_EIXAMPLE")
	var found := City.find_cities("eixample")
	if package.is_empty() or found.is_empty():
		print("SKIPPED city_real: no built city (ci/build-city.sh) or SMOKE_EIXAMPLE")
		return
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	check(main.install_map(package), "installs the Eixample")
	for preset: String in found:
		var path: String = found[preset]
		var checked := City.check(path, "eixample")
		check(checked.ok, "%s: the real city lines up with the real map: %s" % [preset, str(checked)])
		main.open_menu()
		main.menu.map_option.select(main.menu.map_ids().find("eixample"))
		main.menu.map_option.item_selected.emit(main.menu.map_option.selected)
		check(main.menu.city_visible() and preset in main.menu._city_ids, "%s is offered" % preset)
		main.menu.city_option.select(main.menu._city_ids.find(preset))
		var began := Time.get_ticks_msec()
		main.menu.drive_button.pressed.emit()
		var city: Node3D = main.city()
		check(city != null, "%s: the city starts" % preset)
		if city == null:
			continue
		var deadline := Time.get_ticks_msec() + 120000
		var worst := 0.0
		while main.is_loading() and Time.get_ticks_msec() < deadline:
			var frame := Time.get_ticks_msec()
			main._process(DT)
			await process_frame
			worst = maxf(worst, Time.get_ticks_msec() - frame)
		var elapsed := Time.get_ticks_msec() - began
		check(city.is_ready() and main.loading_report().get("result", "") == "ready", "%s: ready" % preset)
		var stats: Dictionary = city.stats()
		print("city %s (%s): loaded in %d ms, worst frame %.0f ms, %s" % [preset, path.get_file(), elapsed, worst, stats])
		if stats.packed:
			check(stats.meshes <= 200 and stats.materials <= 40, "%s: merged, few meshes and materials" % preset)
		# The city covers the map: its boxes, in the world, around the origin of the roads.
		var low := Vector3(INF, INF, INF)
		var high := Vector3(-INF, -INF, -INF)
		for instance: MeshInstance3D in city.mesh_instances():
			var box := instance.global_transform * instance.get_aabb()
			low = low.min(box.position)
			high = high.max(box.end)
		var middle := (low + high) * 0.5
		check(absf(middle.x) < 80.0 and absf(middle.z) < 80.0, "%s: centred on the map: %s" % [preset, str(middle)])
		check(high.x - low.x > 400.0 and high.z - low.z > 400.0 and high.y > 15.0 and low.y > -1.0, "%s: the size of the zone, upright: %s %s" % [preset, str(low), str(high)])
		main.open_menu()
		await process_frame
		City.reap(true)
	main.free()
	City.reap(true)
