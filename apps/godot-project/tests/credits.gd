extends SceneTree
## Headless test of the credits screen: it opens from the menu, closes with
## Esc, Back and "Volver", shows the acknowledgements, and they are the same as
## the ones in docs/THIRD_PARTY_NOTICES.md. Nothing of them is anywhere else on
## the menu or in the HUD.

const Credits := preload("res://credits.gd")
var failed := 0


func _initialize() -> void:
	await process_frame
	await _run()
	if failed == 0:
		print("CREDITS OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _all_text(node: Node, skip: Node) -> String:
	if node == skip:
		return ""
	var text := ""
	if node is Label or node is Button:
		text = node.text
	for child in node.get_children():
		text += "\n" + _all_text(child, skip)
	return text


func _run() -> void:
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	var menu: Control = main.menu
	var screen: Control = menu.credits_screen()
	check(not screen.visible, "closed at first")
	check(menu.credits_button.text == "Créditos", "a Créditos button")
	menu.credits_button.pressed.emit()
	await process_frame
	check(screen.visible, "the button opens it")
	var text: String = screen.text()
	for needle in ["CARLA Simulator, CVC/UAB, https://carla.org", "OpenStreetMap contributors", "ODbL", "solo local", "pendiente de verificación", "THIRD_PARTY_NOTICES"]:
		check(needle in text, "the screen says: " + needle)
	# Esc closes it (the "menu" action), and the menu is still there.
	var escape := InputEventKey.new()
	escape.physical_keycode = KEY_ESCAPE
	escape.pressed = true
	Input.parse_input_event(escape)
	await process_frame
	await process_frame
	check(not screen.visible and menu.visible, "Esc closes it and the menu stays")
	menu.credits_button.pressed.emit()
	screen.back_button().pressed.emit()
	check(not screen.visible, "Volver closes it")
	menu.credits_button.pressed.emit()
	var back := InputEventJoypadButton.new()
	back.button_index = JOY_BUTTON_BACK
	back.pressed = true
	Input.parse_input_event(back)
	await process_frame
	await process_frame
	check(not screen.visible, "the menu action closes it (gamepad Back)")
	screen.close()
	screen.close()
	check(not screen.visible, "closing twice is harmless")
	# Credits and notices nowhere else: not in the menu body, not in the HUD.
	var body := _all_text(menu, screen)
	for forbidden in ["CARLA", "CVC", "OpenStreetMap", "pendiente", "ODbL", "carla.org"]:
		check(not (forbidden in body), "not in the menu body: " + forbidden)
	check(not ("CARLA" in main.hud_text() or "CVC" in main.hud_text()), "nor in the HUD")
	check(not ("CARLA" in main.loading_screen().texts()), "nor on the loading screen")
	main.free()

	# The screen and the documents agree.
	var licenses := FileAccess.get_file_as_string(ProjectSettings.globalize_path("res://").path_join("../../docs/DATA_LICENSES.md").simplify_path())
	check(Credits.CARLA_NAME in licenses, "DATA_LICENSES.md has the CARLA credit line")
	var notices := FileAccess.get_file_as_string(ProjectSettings.globalize_path("res://").path_join("../../docs/THIRD_PARTY_NOTICES.md").simplify_path())
	check(not notices.is_empty(), "read THIRD_PARTY_NOTICES.md")
	check("CVC/UAB" in notices and "https://carla.org" in notices, "THIRD_PARTY_NOTICES.md names CARLA and CVC/UAB")
	check("© OpenStreetMap contributors" in notices and "https://opendatacommons.org/licenses/odbl/1-0/" in notices, "and the OpenStreetMap one")
	check(Credits.OSM.begins_with("© OpenStreetMap contributors"), "the screen's OSM credit")
	for name in ["Godot", "gdext", "MPL-2.0", "Apache-2.0"]:
		check(name in notices, "the notices name " + name)
