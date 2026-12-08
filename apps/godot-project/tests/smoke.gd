extends SceneTree
## Headless smoke test of the real scene with scripted input. Run it through
## ci/godot-smoke.sh, which provides SMOKE_PACKAGE and an empty data directory,
## and also fails on any SCRIPT ERROR in the log.

const DT := 1.0 / 60.0
## The reference line of the included circuit as [curvature, length], from the
## origin heading along +X (simulation frame). The test follows it on its own to
## know where the road goes; the game never uses it.
const CORNER := [1.0 / 30.0, 15.0 * PI]
const CHICANE := 40.0 * PI / 6.0
const CIRCUIT := [
	[0.0, 160.0], CORNER, [0.0, 60.0], CORNER, [0.0, 40.0],
	[-1.0 / 40.0, CHICANE], [1.0 / 40.0, CHICANE],
	[1.0 / 40.0, CHICANE], [-1.0 / 40.0, CHICANE],
	[0.0, 40.0], CORNER, [0.0, 60.0], CORNER,
]

var failed := 0
## Road triangles bucketed by 10 m squares of the ground plane.
var _cells := {}


func _initialize() -> void:
	await process_frame
	# A script error aborts `_run`, which then returns false instead of true.
	if not await _run():
		failed += 1
	if failed == 0:
		print("SMOKE OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _run() -> bool:
	if not ClassDB.class_exists("SimBridge"):
		push_error("FAIL the GDExtension is not loaded")
		return false
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame

	_check_menu(main)
	_check_road(main)
	_drive_a_lap(main)
	_check_cameras(main)
	_check_devices(main)
	_check_failure_can_be_reset(main)
	_check_back_to_menu(main)
	_check_installing(main)
	await _check_recording(main)

	var physics := main.find_children("*", "CollisionObject3D", true, false)
	check(physics.is_empty(), "no Godot physics on simulated actors: %s" % [physics])
	return true


## The menu offers what the core lists, and its button starts a drive.
func _check_menu(main: Node3D) -> void:
	var menu = main.menu
	check(menu.visible, "the game opens on the menu")
	check(main.bridge.snapshot_json() == "", "no world runs in the menu")
	check(menu.map_ids() == ["carsym-circuit"], "lists the included map: %s" % [menu.map_ids()])
	check(menu.vehicle_option.item_count == 3, "lists three vehicles")
	check(menu.vehicle_id() == "sedan", "the default vehicle: " + menu.vehicle_id())
	check(menu.spawn_point() == "salida", "the first spawn point: " + menu.spawn_point())
	check(menu.spawn_option.item_count == 4, "lists the spawn points")
	menu.drive_button.pressed.emit()
	check(not menu.visible, "driving hides the menu")
	var start: Vector3 = main.car().position
	check(absf(start.x - 10.0) < 0.01 and absf(start.z - 2.0) < 0.01, "at salida: %s" % start)


## The drawn road has exactly the triangles of the core.
func _check_road(main: Node3D) -> void:
	var drawn := 0
	var mesh: ArrayMesh = main.road().mesh
	var kinds := PackedStringArray()
	for surface in mesh.get_surface_count():
		var vertices: PackedVector3Array = mesh.surface_get_arrays(surface)[Mesh.ARRAY_VERTEX]
		kinds.append(mesh.surface_get_name(surface))
		drawn += vertices.size() / 3
		for first in range(0, vertices.size(), 3):
			_bucket(vertices[first], vertices[first + 1], vertices[first + 2])

	var core := SimBridge.new()
	var created: Dictionary = JSON.parse_string(core.request(
		'{"op":"create_world","seed":1,"map":{"package":"carsym-circuit"}}'
	))
	var surface: Dictionary = JSON.parse_string(core.request(JSON.stringify(
		{"op": "get_road_surface", "session_id": created.result.session_id}
	)))
	var expected := int(surface.result.triangles_total)
	check(drawn == expected and drawn > 1000, "road triangles %d, core %d" % [drawn, expected])
	check(kinds.size() >= 5, "a material per surface kind: %s" % [kinds])


func _bucket(a: Vector3, b: Vector3, c: Vector3) -> void:
	var low := a.min(b).min(c)
	var high := a.max(b).max(c)
	for x in range(floori(low.x / 10.0), floori(high.x / 10.0) + 1):
		for z in range(floori(low.z / 10.0), floori(high.z / 10.0) + 1):
			_cells.get_or_add(Vector2i(x, z), []).append([a, b, c])


## Height of the drawn road under `at`, or NAN where there is none.
func _road_height(at: Vector3) -> float:
	var best := NAN
	for triangle: Array in _cells.get(Vector2i(floori(at.x / 10.0), floori(at.z / 10.0)), []):
		var a: Vector3 = triangle[0]
		var b: Vector3 = triangle[1]
		var c: Vector3 = triangle[2]
		var area := (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z)
		var v := ((at.x - a.x) * (c.z - a.z) - (c.x - a.x) * (at.z - a.z)) / area
		var w := ((b.x - a.x) * (at.z - a.z) - (at.x - a.x) * (b.z - a.z)) / area
		if v >= -1e-4 and w >= -1e-4 and v + w <= 1.0 + 1e-4:
			var height := a.y + v * (b.y - a.y) + w * (c.y - a.y)
			if is_nan(best) or height > best:
				best = height
	return best


## Centre of the right lane every half metre, in the simulation frame.
func _lane() -> Array[Vector3]:
	var points: Array[Vector3] = []
	var x := 0.0
	var y := 0.0
	var heading := 0.0
	for piece: Array in CIRCUIT:
		var curvature: float = piece[0]
		var steps := ceili(piece[1] / 0.5)
		var step: float = piece[1] / steps
		for i in steps:
			points.append(Vector3(x + 2.0 * sin(heading), y - 2.0 * cos(heading), heading))
			var half := heading + curvature * step / 2.0
			x += cos(half) * step
			y += sin(half) * step
			heading += curvature * step
	return points


## One lap with a steering script, on the drawn road at every frame.
func _drive_a_lap(main: Node3D) -> void:
	main.reset()
	var points := _lane()
	var rest: float = main.car().position.y - _road_height(main.car().position)
	check(rest > 0.5 and rest < 1.2, "stands on the drawn road: %f" % rest)
	var nearest := 20
	var last := points.size() + 20
	var worst_height := 0.0
	var worst_lateral := 0.0
	var highest := 0.0
	var off_road := 0
	var frames := 0
	var speed := 0.0
	while nearest < last and frames < 60 * 180:
		frames += 1
		var position: Vector3 = main.car().position
		var here := Vector2(position.x, -position.z)
		for i in range(nearest, nearest + 20):
			if _flat(points, i).distance_to(here) < _flat(points, nearest).distance_to(here):
				nearest = i
		var forward: Vector3 = main.car().basis.x
		var yaw := atan2(-forward.z, forward.x)
		var along := points[nearest % points.size()].z
		var turn := absf(angle_difference(along, points[(nearest + 20) % points.size()].z))
		var wanted := minf(12.0, 4.0 / maxf(turn, 0.1))
		var target := _flat(points, nearest + int((3.0 + 0.2 * speed) / 0.5))
		var bearing := (target - here).angle() - yaw
		var angle := atan(2.0 * 2.7 * sin(bearing) / maxf((target - here).length(), 1.0))
		var frame: Dictionary = main.drive(
			DT,
			clampf(0.5 * (wanted - speed), 0.0, 1.0),
			clampf(0.2 * (speed - wanted - 0.5), 0.0, 1.0),
			clampf(angle / 0.6, -1.0, 1.0)
		)
		speed = frame.actors[0].speed
		var under := _road_height(main.car().position)
		if is_nan(under):
			off_road += 1
		else:
			worst_height = maxf(worst_height, absf(main.car().position.y - under - rest))
			highest = maxf(highest, under)
		worst_lateral = maxf(worst_lateral, _flat(points, nearest).distance_to(here))
	print("lap: %d frames, height error %.3f m, lateral %.3f m, top %.2f m" % [
		frames, worst_height, worst_lateral, highest
	])
	check(nearest >= last, "completes the lap: %d of %d" % [nearest, last])
	check(off_road == 0, "always over the drawn road: %d frames off" % off_road)
	check(worst_height < 0.1, "stays at road height: %f" % worst_height)
	check(worst_lateral < 1.2, "stays in the lane: %f" % worst_lateral)
	check(highest > 7.9, "climbs to the high straight: %f" % highest)


func _flat(points: Array[Vector3], index: int) -> Vector2:
	var point := points[index % points.size()]
	return Vector2(point.x, point.y)


func _check_cameras(main: Node3D) -> void:
	main.reset()
	check(main.camera_mode() == "exterior", "starts with the chase camera")
	var chase := root.get_camera_3d()
	_press_key(main, KEY_C)
	check(main.camera_mode() == "interior", "C goes inside")
	var inside := root.get_camera_3d()
	check(inside != chase and main.car().is_ancestor_of(inside), "a camera in the car")
	main.reset()
	check(main.camera_mode() == "interior", "reset keeps the camera choice")
	_button(JOY_BUTTON_RIGHT_SHOULDER, true)
	main._process(DT)
	_button(JOY_BUTTON_RIGHT_SHOULDER, false)
	check(main.camera_mode() == "exterior", "the shoulder button goes back out")
	check(not main.car().is_ancestor_of(root.get_camera_3d()), "the chase camera again")


## Key and gamepad events through the input map into the real `_process`.
func _check_devices(main: Node3D) -> void:
	main.reset()
	var start: Vector3 = main.car().position
	_key(KEY_W, true)
	_key(KEY_A, true)
	for i in 120:
		main._process(DT)
	var driven: Vector3 = main.car().position - start
	check(driven.x > 2.0 and driven.z < -0.2, "W and A drive forward and left: %s" % driven)
	_key(KEY_W, false)
	_key(KEY_A, false)
	check(not main.hud_text().begins_with("0 km/h"), "HUD shows speed: " + main.hud_text())

	main.reset()
	_axis(JOY_AXIS_TRIGGER_RIGHT, 1.0)
	_axis(JOY_AXIS_LEFT_X, 1.0)
	for i in 120:
		main._process(DT)
	driven = main.car().position - start
	check(driven.x > 2.0 and driven.z > 0.2, "trigger and stick drive forward and right: %s" % driven)
	_axis(JOY_AXIS_TRIGGER_RIGHT, 0.0)
	_axis(JOY_AXIS_LEFT_X, 0.0)

	var before: String = main.bridge.snapshot_json()
	var drawn: Vector3 = main.car().position
	main.drive(DT * 0.5, 1.0, 0.0, 0.0)
	check(main.bridge.snapshot_json() == before, "interpolating changes no state")
	check(main.car().position != drawn, "interpolating moves the drawing")


## After a failure the car stops, and the reset key still starts over.
func _check_failure_can_be_reset(main: Node3D) -> void:
	main.reset()
	var start: Vector3 = main.car().position
	for i in 120:
		main.drive(DT, 1.0, 0.0, 0.0)
	var before: Vector3 = main.car().position
	main.set_process(true)
	# ci/godot-smoke.sh lets this one error through.
	main._fail("SMOKE-EXPECTED failure")
	check(main.is_processing(), "a failure leaves input being read")
	_key(KEY_W, true)
	for i in 30:
		main._process(DT)
	check(main.car().position == before, "nothing is driven after a failure")
	_key(KEY_W, false)
	_press_key(main, KEY_R)
	check(main.car().position.distance_to(start) < 0.5, "R starts over: %s" % main.car().position)
	check(not main.hud_text().begins_with("SMOKE"), "the HUD recovers: " + main.hud_text())
	main.set_process(false)


func _check_back_to_menu(main: Node3D) -> void:
	_press_key(main, KEY_ESCAPE)
	check(main.menu.visible, "Esc returns to the menu")
	check(main.bridge.snapshot_json() == "", "the world ended")
	check(main.car() == null and main.road() == null, "nothing of it is drawn")


## Installs a local package and drives on it; a bad file changes nothing.
func _check_installing(main: Node3D) -> void:
	var package := OS.get_environment("SMOKE_PACKAGE")
	check(not package.is_empty(), "SMOKE_PACKAGE is set")
	check(not main.install_map(package + ".missing"), "a missing file is refused")
	check(main.menu.status().begins_with("No se pudo"), "and reported: " + main.menu.status())
	check(main.menu.map_ids() == ["carsym-circuit"], "nothing was installed")
	main.menu.file_dialog.file_selected.emit(package)
	check(main.menu.map_ids() == ["carsym-circuit", "hill-junction"], "installed: %s" % [
		main.menu.map_ids()
	])
	check(main.menu.map_id() == "hill-junction", "and selected")
	main.menu.vehicle_option.select(2)
	main.menu.drive_button.pressed.emit()
	check(not main.menu.visible, "drives on the installed map")
	var start: Vector3 = main.car().position
	for i in 120:
		main.drive(DT, 1.0, 0.0, 0.0)
	check(main.car().position.x > start.x + 2.0, "the van moves: %s" % main.car().position)


## Saves a drive with the keyboard and watches it again from the menu.
func _check_recording(main: Node3D) -> void:
	main.open_menu()
	check(main.menu.replay_button.disabled, "nothing to replay yet")
	check(main.menu.map_id() == "hill-junction", "still the installed map")
	main.menu.drive_button.pressed.emit()
	for i in 150:
		main.drive(DT, 1.0, 0.0, 0.1 if i > 60 else 0.0)
	var driven: String = main.bridge.snapshot_json()
	var end: Vector3 = main.car().position
	# A frame of its own: keys pressed earlier still count as just pressed.
	await process_frame
	_press_key(main, KEY_G)
	check(main.hud_text().contains("drive-0001"), "G saves the drive: " + main.hud_text())
	await process_frame
	_press_key(main, KEY_ESCAPE)
	var menu = main.menu
	check(menu.recording_option.item_count == 1, "the menu lists the recording")
	check(not menu.replay_button.disabled, "and offers to replay it")
	menu.replay_button.pressed.emit()
	check(not menu.visible, "replaying hides the menu")
	check(main.car().position.distance_to(end) > 2.0, "starts over: %s" % main.car().position)
	check(main.hud_text().contains("Reproducción"), "says so: " + main.hud_text())
	# The controls of whoever watches change nothing.
	for i in 400:
		main.drive(DT, 0.0, 1.0, -1.0)
	check(main.bridge.snapshot_json() == driven, "ends as the drive did")
	check(main.hud_text().contains("sin divergencias"), "HUD: " + main.hud_text())
	# While driving the car is drawn between the last two ticks, so up to one
	# tick of travel behind where the finished replay shows it.
	check(main.car().position.distance_to(end) < 0.3, "drawn there: %s" % main.car().position)


func _press_key(main: Node3D, key: Key) -> void:
	_key(key, true)
	main._process(DT)
	_key(key, false)
	# `is_action_just_pressed` counts process frames, which this script holds.
	Input.flush_buffered_events()


func _key(key: Key, pressed: bool) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = key
	event.pressed = pressed
	_send(event)


func _button(button: JoyButton, pressed: bool) -> void:
	var event := InputEventJoypadButton.new()
	event.button_index = button
	event.pressed = pressed
	_send(event)


func _axis(axis: JoyAxis, value: float) -> void:
	var event := InputEventJoypadMotion.new()
	event.axis = axis
	event.axis_value = value
	_send(event)


func _send(event: InputEvent) -> void:
	Input.parse_input_event(event)
	Input.flush_buffered_events()
