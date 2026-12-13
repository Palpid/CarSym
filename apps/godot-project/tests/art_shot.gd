extends SceneTree
## Renders Town05 with the art and saves screenshots; needs a real renderer (a
## display, or `xvfb-run -a`), so it is not part of the headless smoke tests:
##
##   SMOKE_TOWN05=assets/maps/town05/town05.carsymmap ART_SHOT_DIR=/some/dir \
##     xvfb-run -a godot --path apps/godot-project --rendering-driver opengl3 \
##     --resolution 1280x720 --script res://tests/art_shot.gd
##
## ART_SHOT_QUALITY (low or full, default full) picks the quality and
## ART_SHOT_VIEWS a comma-separated subset of chase, street, aerial and city.
## Software rendering (llvmpipe) takes about a second per frame. It prints the
## load time, the frame time with the art on screen and what the renderer holds.

const Loader := preload("res://art_loader.gd")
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


func _run() -> bool:
	var out := OS.get_environment("ART_SHOT_DIR")
	var town05 := OS.get_environment("SMOKE_TOWN05")
	var quality := OS.get_environment("ART_SHOT_QUALITY")
	if quality.is_empty():
		quality = "full"
	if Loader.find_package("town05").is_empty() or town05.is_empty() or out.is_empty():
		print("SKIPPED art_shot: needs the art package, SMOKE_TOWN05 and ART_SHOT_DIR")
		return true
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	check(main.install_map(town05), "installs Town05")
	main.menu.art_option.select(["off", "low", "full"].find(quality))
	var started := Time.get_ticks_msec()
	main.menu.drive_button.pressed.emit()
	var art: Node3D = main.art()
	check(art != null, "the art starts")
	if art == null:
		return false
	while not art.is_done() and Time.get_ticks_msec() - started < 240000:
		main.drive(DT, 0.0, 0.0, 0.0)
		art.step(Loader.FRAME_BUDGET_MS)
		await process_frame
	print("art %s loaded in %d ms: %s" % [quality, Time.get_ticks_msec() - started, art.stats()])
	check(art.is_done(), "the art finishes")
	main.menu.visible = false
	main._hud.visible = true
	var camera: Camera3D = main._camera
	var car: Node3D = main.car()
	var at := car.position
	var ahead := -car.basis.x * -1.0
	var views := {
		"chase": [Vector3.ZERO, Vector3.ZERO],
		"street": [at + Vector3(0, 6, 0) + ahead * -14.0, at + ahead * 40.0 + Vector3(0, 3, 0)],
		"aerial": [at + Vector3(0, 90, 0) + ahead * -90.0, at + ahead * 40.0],
		"city": [at + Vector3(0, 260, 0) + ahead * -260.0, at + ahead * 120.0],
	}
	var wanted := OS.get_environment("ART_SHOT_VIEWS")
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
		# Frame time with this view on screen.
		var frames := 24
		var began := Time.get_ticks_usec()
		for i in frames:
			await process_frame
		var ms := (Time.get_ticks_usec() - began) / 1000.0 / frames
		await RenderingServer.frame_post_draw
		var image := root.get_viewport().get_texture().get_image()
		var path := out.path_join("town05-%s-%s.png" % [quality, name])
		check(image.save_png(path) == OK, "saved " + path)
		print(
			"view %s: %.1f ms per frame, %d draw calls, %d objects, %.0f k primitives, %.0f MiB of textures, %.0f MiB of buffers -> %s"
			% [
				name, ms,
				RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME),
				RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_OBJECTS_IN_FRAME),
				RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_PRIMITIVES_IN_FRAME) / 1000.0,
				RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TEXTURE_MEM_USED) / 1048576.0,
				RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_BUFFER_MEM_USED) / 1048576.0,
				path,
			]
		)
	print("static memory %.0f MiB, adapter: %s" % [OS.get_static_memory_usage() / 1048576.0, RenderingServer.get_video_adapter_name()])
	return true
