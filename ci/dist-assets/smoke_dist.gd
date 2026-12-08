extends Node
## Drives the exported game headless through its real menu and input map, in real
## time: menu, included map, drive, back, install a map package, drive on it and
## quit with the menu button.
##
## The official release template ignores --script, so ci/dist-smoke.sh adds this
## as an autoload in an override.cfg next to its extracted copy of the game, and
## gives the package to install in CARSYM_SMOKE_PACKAGE.

var failed := 0


func _ready() -> void:
	# The main scene enters the tree after the autoloads.
	await get_tree().process_frame
	await get_tree().process_frame
	# A script error aborts `_run`, which then returns false instead of true.
	if not await _run():
		get_tree().quit(1)


func check(condition: bool, label: String) -> void:
	if condition:
		print("ok " + label)
	else:
		failed += 1
		push_error("FAIL " + label)


func _run() -> bool:
	check(not OS.has_feature("editor") and not OS.is_debug_build(), "an exported release build")
	var main := get_tree().current_scene
	var menu = main.menu
	check(menu.visible, "opens on the menu")
	check(menu.map_ids() == ["carsym-circuit"], "only the included map: %s" % [menu.map_ids()])
	await _drive(main, "carsym-circuit")

	menu.file_dialog.file_selected.emit(OS.get_environment("CARSYM_SMOKE_PACKAGE"))
	check(menu.map_id() == "hill-junction", "installs the package: " + menu.status())
	await _drive(main, "hill-junction")

	if failed == 0:
		print("DIST SMOKE OK")
		menu.quit_button.pressed.emit()
	else:
		get_tree().quit(1)
	return true


## Starts the selected map with the menu button, accelerates and returns.
func _drive(main: Node, map: String) -> void:
	check(main.menu.map_id() == map, "selected: " + map)
	main.menu.drive_button.pressed.emit()
	check(not main.menu.visible, "starts driving on " + map)
	var start: Vector3 = main.car().position
	_key(KEY_W, true)
	await get_tree().create_timer(3.0).timeout
	_key(KEY_W, false)
	var distance: float = main.car().position.distance_to(start)
	check(distance > 2.0, "W moves the car on %s: %.1f m" % [map, distance])
	check(not main.hud_text().begins_with("0 km/h"), "the HUD shows speed")
	# `is_action_just_pressed` holds only in the frame of the event, so the key
	# goes down at the start of a frame, before the nodes are processed.
	await get_tree().process_frame
	_key(KEY_ESCAPE, true)
	await get_tree().process_frame
	_key(KEY_ESCAPE, false)
	check(main.menu.visible, "Esc returns to the menu")


func _key(key: Key, pressed: bool) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = key
	event.pressed = pressed
	Input.parse_input_event(event)
	Input.flush_buffered_events()
