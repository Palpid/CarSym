extends SceneTree
## Headless test of leaving the art while it loads, and of the loading screen.
## Regression of "Object is locked and can't be freed": the texture threads ran a
## method of the loader node, which kept the node locked while they worked, so
## going back to the menu during (or right after) a load could not free it.
##
## Run through ci/godot-smoke.sh (SMOKE_PACKAGE: a map package, SMOKE_ART_DIR: a
## scratch directory) or alone with those two variables set. Against the real
## Town05 package (when this machine has it) it also measures how long the
## loading screen stays up and prints it.

const Fixture := preload("res://tests/art_fixture.gd")
const Loader := preload("res://art_loader.gd")
const DT := 1.0 / 60.0

var failed := 0
var _dir := ""
var _package_path := ""
var _original_package := ""


func _initialize() -> void:
	await process_frame
	if not await _run():
		failed += 1
	if failed == 0:
		print("ART LOADING OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _run() -> bool:
	if not ClassDB.class_exists("ArtPackage"):
		push_error("FAIL the GDExtension has no ArtPackage")
		return false
	_dir = OS.get_environment("SMOKE_ART_DIR")
	if _dir.is_empty():
		_dir = OS.get_temp_dir()
	_original_package = OS.get_environment(Loader.ENV_PACKAGE)
	_package_path = _dir.path_join("loading.carsymart")
	check(Fixture.write(_package_path, Fixture.package("hill-junction")), "wrote the package")
	await _check_free_while_decoding()
	await _check_cancel_and_exit_tree()
	await _check_game()
	await _check_real()
	return true


func _loader() -> Node3D:
	var loader: Node3D = Loader.new()
	root.add_child(loader)
	check(loader.open(_package_path).ok, "opens")
	return loader


func _objects() -> int:
	return int(Performance.get_monitor(Performance.OBJECT_COUNT))


## A loader whose decoders are running can be freed at once: nothing keeps it locked.
func _check_free_while_decoding() -> void:
	OS.set_environment(Loader.ENV_RADIUS, "0")
	await process_frame
	var before := _objects()
	var raced := 0
	for round_ in 6:
		var loader := _loader()
		loader.set_process(false)
		loader.start("full", Vector2.ZERO, 0.0)
		loader.step(5.0)
		if loader._in_flight > 0:
			raced += 1
		loader.free()
		check(not is_instance_valid(loader), "round %d: freed with decoders running" % round_)
	check(raced > 0, "the decoders were running when it was freed (%d of 6)" % raced)
	await process_frame
	await process_frame
	check(_objects() <= before + 2, "no objects left behind: %d before, %d after" % [before, _objects()])
	OS.set_environment(Loader.ENV_RADIUS, "")


## `cancel` joins the threads and is safe twice; leaving the tree ends the work.
func _check_cancel_and_exit_tree() -> void:
	OS.set_environment(Loader.ENV_RADIUS, "0")
	var loader := _loader()
	loader.set_process(false)
	loader.start("full", Vector2.ZERO, 0.0)
	loader.step(5.0)
	var began := Time.get_ticks_usec()
	loader.cancel()
	var ms := (Time.get_ticks_usec() - began) / 1000.0
	print("cancel with decoders running: joined in %.1f ms" % ms)
	check(loader.is_cancelled() and not loader.is_running() and not loader.is_done(), "cancelled, not done")
	check(loader._threads.is_empty() and loader._in_flight == 0 and loader._queue.is_empty(), "no thread, nothing queued")
	check(not loader.step(5.0), "a cancelled loader does no more work")
	loader.cancel()
	check(not loader.is_ready(), "and is never ready")
	loader.free()

	var leaving := _loader()
	leaving.set_process(false)
	leaving.start("full", Vector2.ZERO, 0.0)
	leaving.step(5.0)
	root.remove_child(leaving)
	check(leaving._threads.is_empty() and leaving.is_cancelled(), "leaving the tree cancels")
	leaving.free()

	# Done first, then cancelled: still fine, and still done.
	var finished := _loader()
	finished.start("low", Vector2.ZERO, 0.0)
	check(finished.build_blocking(20.0) and finished.is_ready() and finished.is_done(), "a small load is ready and done")
	check(is_equal_approx(finished.ready_progress(), 1.0) and is_equal_approx(finished.progress(), 1.0), "at 100 %")
	finished.cancel()
	check(finished.is_done(), "cancelling after the end changes nothing")
	finished.free()
	OS.set_environment(Loader.ENV_RADIUS, "")


## The game: a main scene with the map installed and the fixture as its art.
func _new_main() -> Node3D:
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	return main


func _start_art_drive(main: Node3D, quality_index: int, map_id := "hill-junction") -> void:
	main.open_menu()
	main.menu.art_option.select(quality_index)
	check(main.menu.map_id() == map_id, "on the installed map")
	main.menu.drive_button.pressed.emit()


func _press_menu_key(main: Node3D) -> void:
	Input.action_press("menu")
	main._process(DT)
	Input.action_release("menu")


func _check_game() -> void:
	var package := OS.get_environment("SMOKE_PACKAGE")
	check(not package.is_empty(), "SMOKE_PACKAGE is set")
	OS.set_environment(Loader.ENV_PACKAGE, _package_path)
	OS.set_environment(Loader.ENV_RADIUS, "0")
	var main := _new_main()
	await process_frame
	check(main.install_map(package), "installs the map")
	var before := _objects()

	# Esc in the middle of the load, with decoders running: the original error path.
	_start_art_drive(main, 2)
	var art: Node3D = main.art()
	check(art != null and main.is_loading() and main.loading_screen().visible, "loading, behind the screen")
	art.set_process(false)
	art.step(5.0)
	check(art._in_flight > 0 or art._queue.size() > 0 or not art.is_ready(), "the art is not ready yet")
	_press_menu_key(main)
	check(main.menu.visible and main.art() == null and not main.is_loading(), "Esc: the menu is back, no art")
	check(not main.loading_screen().visible, "and the loading screen is gone")
	check("cancelada" in main.menu.status() and main.loading_report().result == "cancelled", "the menu says it was cancelled: " + main.menu.status())
	check(art._threads.is_empty() and art.is_cancelled(), "the threads were joined")
	await process_frame
	check(not is_instance_valid(art), "the old loader is freed")

	# The Cancel button does the same.
	_start_art_drive(main, 1)
	art = main.art()
	art.set_process(false)
	art.step(5.0)
	main.loading_screen().cancel_button().pressed.emit()
	main._process(DT)
	check(main.menu.visible and main.art() == null and not main.is_loading(), "Cancel: the menu is back")
	await process_frame
	check(not is_instance_valid(art), "Cancel: the loader is freed")

	# Esc right after it finished (a frame later, as in a real run).
	_start_art_drive(main, 2)
	art = main.art()
	check(art.build_blocking(20.0), "builds")
	main._process(DT)
	check(not main.is_loading() and not main.loading_screen().visible and main.loading_report().result == "ready", "ready: the screen is gone")
	_press_menu_key(main)
	check(main.menu.visible and main.art() == null, "Esc after the load: the menu")
	await process_frame
	check(not is_instance_valid(art), "the finished loader is freed")

	# A drive that never had art, and a new drive after a cancelled one.
	main.menu.art_option.select(0)
	main.menu.drive_button.pressed.emit()
	check(main.art() == null and not main.is_loading() and not main.loading_screen().visible, "no art: no loading screen")
	main.open_menu()
	await process_frame
	await process_frame
	check(_objects() <= before + 40, "no objects left behind by the menu round trips: %d before, %d after" % [before, _objects()])

	_check_screen_and_pause(main)
	_check_timeout(main)
	await _check_determinism(main)
	main.free()
	OS.set_environment(Loader.ENV_PACKAGE, "")
	OS.set_environment(Loader.ENV_RADIUS, "")


## While loading: only the map name, the bar and the percentage (no credits, no
## notices), the progress never goes down, and the simulation does not move.
func _check_screen_and_pause(main: Node3D) -> void:
	_start_art_drive(main, 2)
	var screen: Control = main.loading_screen()
	var art: Node3D = main.art()
	art.set_process(false)
	var tick: int = main.drive(0.0, 0.0, 0.0, 0.0).tick
	var last := -1.0
	var steps := 0
	var deadline := Time.get_ticks_msec() + 30000
	while not art.is_ready() and Time.get_ticks_msec() < deadline:
		art.step(0.5)
		OS.delay_msec(1)
		main._process(DT)
		check(art.ready_progress() >= last, "progress never goes down")
		last = art.ready_progress()
		steps += 1
		if main.is_loading():
			check(screen.status_text().begins_with("Cargando arte de Hill"), "Spanish status with the map: " + screen.status_text())
			check(" %" in screen.status_text() and screen.bar_value() <= 99.0, "a percentage below 100 while loading: " + screen.status_text())
	var text: String = screen.texts()
	check(not ("CARLA" in text or "CVC" in text or "pendiente" in text or "local" in text), "no credit or notice on the loading screen: " + text)
	check(main.drive(0.0, 0.0, 0.0, 0.0).tick == tick, "the simulation did not move while loading")
	check(art.is_ready() and last < 1.0 + 1e-6, "ready at the end")
	main._process(DT)
	check(not main.is_loading() and not screen.visible, "the screen goes away at 100 %")
	check(is_equal_approx(art.frame_budget_ms, Loader.FRAME_BUDGET_MS), "and the loader goes back to its small budget")
	main.open_menu()


## A stalled load gives up with a message and the drive goes on without art.
func _check_timeout(main: Node3D) -> void:
	OS.set_environment("CARSYM_ART_STALL_S", "0.05")
	main.loading_message_ms = 1
	_start_art_drive(main, 1)
	var art: Node3D = main.art()
	art.set_process(false)
	check(main.is_loading(), "loading")
	OS.delay_msec(120)
	main._process(DT)
	check(main.loading_report().get("result", "") == "timeout" and main.art() == null, "stalled: it gives up")
	check(main.loading_screen().message_text() != "" and main.loading_screen().visible, "the screen says so: " + main.loading_screen().message_text())
	check(main.art_note() != "" and "Arte" not in main.hud_text() and "arte" not in main.hud_text(), "the HUD stays clean: " + main.hud_text())
	check(main.find_children("Ground", "MeshInstance3D", true, false).all(func(n: Node) -> bool: return n.visible), "the plain ground is back")
	OS.delay_msec(5)
	main._process(DT)
	check(not main.is_loading() and not main.loading_screen().visible, "then the screen goes and the drive is there")
	var moved: Dictionary = main.drive(DT, 1.0, 0.0, 0.0)
	check(moved.ok and moved.tick > 0, "and it drives")
	OS.set_environment("CARSYM_ART_STALL_S", "")
	main.loading_message_ms = 3000
	main.open_menu()


## One recording with art and one without are the same drive.
func _check_determinism(main: Node3D) -> void:
	var results := []
	for quality_index in [0, 2]:
		_start_art_drive(main, quality_index)
		if main.art() != null:
			check(main.art().build_blocking(20.0), "builds")
			main._process(DT)
		check(not main.is_loading(), "driving")
		var last := {}
		for i in 180:
			last = main.drive(DT, 1.0 if i < 120 else 0.0, 0.0 if i < 120 else 0.5, 0.2 if i % 40 < 20 else -0.2)
		var saved: Dictionary = main.bridge.save_recording()
		check(saved.ok, "saved")
		results.append({
			"tick": last.tick, "position": main.car().position,
			"bytes": FileAccess.get_file_as_bytes(saved.path), "ticks": saved.ticks,
		})
		main.open_menu()
		await process_frame
	check(results[0].tick == results[1].tick and results[0].position == results[1].position, "same tick and place with and without art: %d %d %s %s" % [results[0].tick, results[1].tick, results[0].position, results[1].position])
	check(results[0].ticks == results[1].ticks and results[0].bytes == results[1].bytes, "the recordings are the same bytes")


# --- The real package ---------------------------------------------------------


func _check_real() -> void:
	OS.set_environment(Loader.ENV_PACKAGE, _original_package)
	OS.set_environment(Loader.ENV_RADIUS, "")
	var path := Loader.find_package("town05")
	var town05 := OS.get_environment("SMOKE_TOWN05")
	if path.is_empty() or town05.is_empty():
		print("SKIPPED art_loading real: no art package or SMOKE_TOWN05")
		return
	var main := _new_main()
	main.set_process(true)
	await process_frame
	check(main.install_map(town05), "installs Town05")
	var plan := [["low", 1, 5.0], ["low", 1, 5.0], ["low", 1, 30.0], ["full", 2, 5.0], ["full", 2, 30.0]]
	if OS.get_environment("SMOKE_REAL_ONLY_FULL") != "":
		plan = [["full", 2, 30.0]]
	for entry: Array in plan:
		await _measure_real(main, entry[0], entry[1], entry[2])
	# Cancel in the middle of the full load, then once more: a new drive loads again.
	for attempt in 2:
		_start_art_drive(main, 2, "town05")
		var art: Node3D = main.art()
		var waited := 0
		while art.stats().groups == 0 or art._next_group < 20:
			await process_frame
			waited += 1
			if waited > 2000:
				break
		var began := Time.get_ticks_usec()
		Input.action_press("menu")
		await process_frame
		Input.action_release("menu")
		print("real: Esc in the middle of the full load, back to the menu in %.0f ms" % ((Time.get_ticks_usec() - began) / 1000.0))
		check(main.menu.visible and main.art() == null and (not is_instance_valid(art) or art._threads.is_empty()), "real: cancelled cleanly (%d)" % attempt)
		await process_frame
		check(not is_instance_valid(art), "real: the loader is freed")
	main.free()


func _measure_real(main: Node3D, quality: String, index: int, budget_ms: float) -> void:
	main.open_menu()
	main.loading_budget_ms = budget_ms
	main.menu.art_option.select(index)
	var started := Time.get_ticks_msec()
	main.menu.drive_button.pressed.emit()
	var art: Node3D = main.art()
	var frames := 0
	var worst := 0.0
	var previous := Time.get_ticks_usec()
	while main.is_loading() and Time.get_ticks_msec() - started < 240000:
		await process_frame
		var now := Time.get_ticks_usec()
		worst = maxf(worst, (now - previous) / 1000.0)
		previous = now
		frames += 1
	var screen_ms := Time.get_ticks_msec() - started
	var up_ms: int = main.loading_report().get("ms", -1)
	check(not main.is_loading() and main.loading_report().get("result", "") == "ready", "real %s: the screen ends with the art ready" % quality)
	check(art.is_ready(), "real %s: ready" % quality)
	var stats: Dictionary = art.stats()
	var left_ms := Time.get_ticks_msec()
	while not art.is_done() and Time.get_ticks_msec() - started < 240000:
		await process_frame
	print(
		"LOADING %s, budget %.0f ms: screen up %d ms (%d ms from the click, which includes starting the world), %d frames (worst frame %.0f ms), %d groups, %d instances, "
		% [quality, budget_ms, up_ms, screen_ms, frames, worst, stats.groups, stats.instances]
		+ "textures near %d, rest streamed %d ms more (all %d loaded / %d skipped)"
		% [art._near_keys.size(), Time.get_ticks_msec() - left_ms, art.stats().textures_loaded, art.stats().textures_skipped]
	)
	check(art.stats().textures_failed == 0, "real %s: every texture decoded" % quality)
	main.open_menu()
