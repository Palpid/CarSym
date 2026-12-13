extends SceneTree
## Real-data smoke test of the art loader: Town05 with the local art package.
## Prints SKIPPED when the package (never in the repository) is not there.
## ci/godot-smoke.sh provides SMOKE_TOWN05, the Town05 map package.
##
## Run alone: godot --headless --path apps/godot-project --script res://tests/art_real.gd

const Loader := preload("res://art_loader.gd")
const DT := 1.0 / 60.0
## No frame after the first may take longer than this while the art loads (the UI
## never freezes). Loose on purpose: CI runs the debug build of the extension,
## several times slower than the release one (docs/ART_PACKAGE.md has both).
const MAX_FRAME_MS := 600.0
const TIMEOUT_MS := 180000

var failed := 0


func _initialize() -> void:
	await process_frame
	if not await _run():
		failed += 1
	if failed == 0:
		print("ART REAL OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _run() -> bool:
	var path := Loader.find_package("town05")
	if path.is_empty():
		print("SKIPPED art_real: no art package (data/raw/carla-content/art/town05.carsymart or CARSYM_ART_PACKAGE)")
		return true
	var town05 := OS.get_environment("SMOKE_TOWN05")
	if town05.is_empty():
		print("SKIPPED art_real: SMOKE_TOWN05 is not set")
		return true
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	check(main.install_map(town05), "installs Town05: " + main.menu.status())
	check(main.menu.map_id() == "town05" and main.menu.art_visible(), "the art option is offered for Town05")
	for quality: String in ["off", "low", "full"]:
		await _measure(main, quality, path)
	main.free()
	return true


func _measure(main: Node3D, quality: String, path: String) -> void:
	main.open_menu()
	main.menu.art_option.select(["off", "low", "full"].find(quality))
	var started := Time.get_ticks_msec()
	main.menu.drive_button.pressed.emit()
	var started_us := Time.get_ticks_usec()
	var art: Node3D = main.art()
	if quality == "off":
		# The baseline: the first frame of a drive without art.
		var first := Time.get_ticks_usec()
		main.drive(DT, 0.0, 0.0, 0.0)
		await process_frame
		print("ART off: drive started in %d ms, first frame %.1f ms" % [Time.get_ticks_msec() - started, (Time.get_ticks_usec() - first) / 1000.0])
		check(art == null and main.art() == null, "off: no art")
		return
	check(art != null, "%s: the art starts with the drive" % quality)
	if art == null:
		return
	var open_ms := Time.get_ticks_msec() - started
	var worst_ms := 0.0
	var first_ms := 0.0
	var frames := 0
	var total_ms := 0.0
	var previous := Time.get_ticks_usec()
	while not art.is_done() and Time.get_ticks_msec() - started < TIMEOUT_MS:
		main.drive(DT, 0.0, 0.0, 0.0)
		art.step(Loader.FRAME_BUDGET_MS)
		await process_frame
		var now := Time.get_ticks_usec()
		var frame_ms := (now - previous) / 1000.0
		previous = now
		if frames == 0:
			first_ms = frame_ms
		else:
			worst_ms = maxf(worst_ms, frame_ms)
		total_ms += frame_ms
		frames += 1
		if frames % 120 == 0 and OS.get_environment("SMOKE_VERBOSE") != "":
			print("  ... ", quality, " ", art.stats().groups, " groups, next ", art._next_group, ", queue ", art._queue.size(), ", in flight ", art._in_flight, ", resolved ", art._resolved.size(), "/", art._requested.size())
	check(art.is_done(), "%s: the art finishes" % quality)
	var load_ms := (Time.get_ticks_usec() - started_us) / 1000.0
	var stats: Dictionary = art.stats()
	check(stats.instances > 500 and stats.groups > 50, "%s: something was placed: %s" % [quality, stats])
	check(stats.textures_failed == 0, "%s: every texture decoded: %s" % [quality, stats])
	check(worst_ms < MAX_FRAME_MS, "%s: no frame froze (worst %.1f ms)" % [quality, worst_ms])
	# Steady state: the frames after the art is there (the simulation and the loader idle).
	var steady := Time.get_ticks_usec()
	for i in 120:
		main.drive(DT, 0.5, 0.0, 0.0)
		await process_frame
	var steady_ms := (Time.get_ticks_usec() - steady) / 1000.0 / 120.0
	print(
		"ART %s: drive started in %d ms, art loaded in %.0f ms over %d frames (first frame %.1f ms, worst after it %.1f ms), "
		% [quality, open_ms, load_ms, frames, first_ms, worst_ms]
		+ "main thread: meshes %.0f ms, textures %.0f ms, workers %.0f ms, worst loader step %.1f ms; %d groups, %d instances, %d meshes, %d surfaces, %d materials, textures %d loaded / %d skipped, "
		% [stats.main_mesh_ms, stats.main_texture_ms, stats.worker_ms, stats.worst_step_ms, stats.groups, stats.instances, stats.meshes, stats.surfaces, stats.materials, stats.textures_loaded, stats.textures_skipped]
		+ "%.0f MiB of textures, static memory %.0f MiB, %.2f ms per frame afterwards (headless, no GPU)"
		% [stats.texture_bytes / 1048576.0, OS.get_static_memory_usage() / 1048576.0, steady_ms]
	)
	main.art().free()
	main._art = null
