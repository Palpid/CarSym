extends SceneTree
## Renders the player's car and the traffic with the real vehicle art and saves screenshots; needs a
## real renderer (a display, or `xvfb-run -a`), so it is not part of the headless smoke tests:
##
##   SMOKE_GRID=/path/to/synthetic-grid.carsymmap VEHICLE_SHOT_DIR=/some/dir \
##     xvfb-run -a godot --path apps/godot-project --rendering-driver opengl3 \
##     --resolution 1280x720 --script res://tests/vehicle_shot.gd
##
## VEHICLE_SHOT_QUALITY (low or full, default low) picks the quality, VEHICLE_SHOT_TRAFFIC the
## number of traffic vehicles (default 200). It prints the time the loading screen was up, the
## worst frame while it was, and the frame time with the vehicles on screen.

const Loader := preload("res://vehicle_art.gd")
const DT := 1.0 / 60.0

var failed := 0


func _initialize() -> void:
	await process_frame
	await _run()
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _wait_loading(main: Node3D, label: String) -> void:
	var began := Time.get_ticks_msec()
	var worst := 0.0
	var last := Time.get_ticks_usec()
	while main.is_loading() and Time.get_ticks_msec() - began < 240000:
		await process_frame
		var now := Time.get_ticks_usec()
		worst = maxf(worst, (now - last) / 1000.0)
		last = now
	print("%s: loading screen up %d ms, worst frame %.0f ms, report %s" % [label, Time.get_ticks_msec() - began, worst, main.loading_report()])


func _shot(out: String, name: String, frames_to_wait: int = 3) -> void:
	for i in frames_to_wait:
		await process_frame
	var frames := 12
	var began := Time.get_ticks_usec()
	for i in frames:
		await process_frame
	var ms := (Time.get_ticks_usec() - began) / 1000.0 / frames
	await RenderingServer.frame_post_draw
	var image := root.get_viewport().get_texture().get_image()
	var path := out.path_join("vehicles-%s.png" % name)
	check(image.save_png(path) == OK, "saved " + path)
	print("view %s: %.1f ms per frame, %d draw calls, %d objects, %.0f k primitives, %.0f MiB of textures -> %s" % [
		name, ms,
		RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME),
		RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_OBJECTS_IN_FRAME),
		RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_PRIMITIVES_IN_FRAME) / 1000.0,
		RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TEXTURE_MEM_USED) / 1048576.0,
		path,
	])


func _run() -> void:
	var out := OS.get_environment("VEHICLE_SHOT_DIR")
	var grid := OS.get_environment("SMOKE_GRID")
	var quality := OS.get_environment("VEHICLE_SHOT_QUALITY")
	if quality.is_empty():
		quality = "low"
	var traffic := OS.get_environment("VEHICLE_SHOT_TRAFFIC").to_int()
	if traffic <= 0:
		traffic = 200
	if Loader.find_vehicle_package().is_empty() or grid.is_empty() or out.is_empty():
		print("SKIPPED vehicle_shot: needs the vehicle package, SMOKE_GRID and VEHICLE_SHOT_DIR")
		return
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	await process_frame
	check(main.install_map(grid), "installs the grid")
	main.menu.vehicle_art_option.select(["off", "low", "full"].find(quality))
	main.menu.drive_button.pressed.emit()
	await _wait_loading(main, "player")
	check(main.car().art_applied() or main.vehicle_art() != null, "the vehicle art is on")
	main.change_traffic(traffic - main.traffic_count())
	main.toggle_traffic()
	await _wait_loading(main, "traffic")
	for i in 240:
		await process_frame
	main.set_process(false)
	var car: Node3D = main.car()
	var camera: Camera3D = main._camera
	print("player model %s, traffic of %d: %s" % [car.art_model_id(), main.traffic_view().vehicle_count(), main.traffic_view().art_counts()])
	if OS.get_environment("VEHICLE_SHOT_ONLY") == "interior":
		main.toggle_camera()
		await _shot(out, "interior-%s" % quality)
		main.free()
		return
	await _shot(out, "chase-%s" % quality)
	# Close views of the player's car: from the front left and from the side, low.
	var at := car.position
	var forward := car.basis.x
	var left := -car.basis.z
	for view: Array in [
		["front", at + forward * 5.0 + left * 2.5 + Vector3(0, 1.0, 0)],
		["side", at + left * 5.5 + Vector3(0, 0.9, 0)],
		["rear", at - forward * 5.5 - left * 1.5 + Vector3(0, 1.3, 0)],
	]:
		camera.global_position = view[1]
		camera.look_at(at + Vector3(0, 0.5, 0))
		await _shot(out, "%s-%s" % [view[0], quality])
	# The driver's eyes.
	main.toggle_camera()
	await _shot(out, "interior-%s" % quality)
	main.toggle_camera()
	# Traffic at a distance, from above.
	camera.make_current()
	camera.global_position = at + Vector3(0, 40, 0) - forward * 40.0
	camera.look_at(at + forward * 30.0)
	await _shot(out, "traffic-%s" % quality)
	print("static memory %.0f MiB, adapter: %s" % [OS.get_static_memory_usage() / 1048576.0, RenderingServer.get_video_adapter_name()])
	main.free()
