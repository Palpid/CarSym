extends SceneTree
## Renders the Eixample with the OSM city and saves screenshots; needs a real renderer
## (a display, or `xvfb-run -a`) and a built city (ci/build-city.sh), so it is not part
## of the headless smoke tests:
##
##   CITY_SHOT_DIR=target/tmp/city-game CITY_SHOT_PRESET=cc0 \
##     xvfb-run -a godot --path apps/godot-project --rendering-driver opengl3 \
##     --resolution 1280x720 --script res://tests/city_shot.gd
##
## CITY_SHOT_PRESET: cc0 or local-carla (default cc0); CITY_SHOT_VIEWS: a comma list of
## chase, street, street2, aerial, city, roof (default all); CARSYM_CITY_GLB picks one file
## (for example the unpacked glb, to measure it). Prints the load time, then per view the
## frame time, draw calls, objects and memory that the renderer reports (llvmpipe: a proxy).

const DT := 1.0 / 60.0

var failed := 0


func _initialize() -> void:
	await process_frame
	if not await _run():
		failed += 1
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _info(what: int) -> float:
	return RenderingServer.get_rendering_info(what)


func _run() -> bool:
	var out := OS.get_environment("CITY_SHOT_DIR")
	var preset := OS.get_environment("CITY_SHOT_PRESET")
	if preset.is_empty():
		preset = "cc0"
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	var City := load("res://city_visuals.gd")
	if out.is_empty() or not City.find_cities("eixample").has(preset):
		print("SKIPPED city_shot: needs a built city (ci/build-city.sh) and CITY_SHOT_DIR")
		return true
	var maps: Array = main.menu.map_ids()
	check("eixample" in maps, "the Eixample is installed")
	if not "eixample" in maps:
		return false
	main.menu.map_option.select(maps.find("eixample"))
	main.menu.map_option.item_selected.emit(maps.find("eixample"))
	check(main.menu.city_visible(), "the menu offers the city")
	main.menu.city_option.select(main.menu._city_ids.find(preset))
	var started := Time.get_ticks_msec()
	main.menu.drive_button.pressed.emit()
	var city: Node3D = main.city()
	check(city != null, "the city starts")
	if city == null:
		return false
	main.loading_budget_ms = 30.0
	var frames := 0
	while main.is_loading() and Time.get_ticks_msec() - started < 240000:
		main._process_loading()
		await process_frame
		frames += 1
	var loaded_ms := Time.get_ticks_msec() - started
	print("city %s loaded in %d ms (%d frames): %s" % [preset, loaded_ms, frames, city.stats()])
	check(city.is_ready(), "the city is ready")
	main.menu.visible = false
	main._hud.visible = true
	var camera: Camera3D = main._camera
	var car: Node3D = main.car()
	var at := car.position
	var ahead := -car.basis.x * -1.0
	var views := {
		"chase": [Vector3.ZERO, Vector3.ZERO],
		"street": [at + Vector3(0, 1.8, 0) + ahead * -2.0, at + ahead * 90.0 + Vector3(0, 6.0, 0)],
		"street2": [at + Vector3(0, 2.0, 0) + ahead * 60.0, at + ahead * 120.0 + Vector3(0, 9.0, 0)],
		"aerial": [at + Vector3(0, 90, 0) + ahead * -90.0, at + ahead * 40.0],
		"city": [at + Vector3(0, 260, 0) + ahead * -260.0, at + ahead * 120.0],
		"roof": [at + Vector3(0, 40, 0) + ahead * -20.0, at + ahead * 80.0 + Vector3(0, 10, 0)],
	}
	var wanted := OS.get_environment("CITY_SHOT_VIEWS")
	camera.far = 3000.0
	for name: String in views:
		if not wanted.is_empty() and not name in wanted.split(","):
			continue
		if name == "chase":
			main.drive(0.0, 0.0, 0.0, 0.0)
		else:
			camera.global_position = views[name][0]
			camera.look_at(views[name][1])
		for i in 3:
			await process_frame
		var count := 12
		var began := Time.get_ticks_usec()
		for i in count:
			await process_frame
		var ms := (Time.get_ticks_usec() - began) / 1000.0 / count
		await RenderingServer.frame_post_draw
		var image := root.get_viewport().get_texture().get_image()
		var path := out.path_join("%s-%s.png" % [preset, name])
		check(image.save_png(path) == OK, "saved " + path)
		print(
			"view %s: %.1f ms per frame, %d draw calls, %d objects, %.0f k primitives, %.0f MiB of textures, %.0f MiB of buffers -> %s"
			% [
				name, ms,
				_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME),
				_info(RenderingServer.RENDERING_INFO_TOTAL_OBJECTS_IN_FRAME),
				_info(RenderingServer.RENDERING_INFO_TOTAL_PRIMITIVES_IN_FRAME) / 1000.0,
				_info(RenderingServer.RENDERING_INFO_TEXTURE_MEM_USED) / 1048576.0,
				_info(RenderingServer.RENDERING_INFO_BUFFER_MEM_USED) / 1048576.0,
				path,
			]
		)
	print("static memory %.0f MiB, adapter: %s" % [OS.get_static_memory_usage() / 1048576.0, RenderingServer.get_video_adapter_name()])
	return true
