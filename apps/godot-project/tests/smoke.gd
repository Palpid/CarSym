extends SceneTree
## Headless smoke test of the real scene with scripted input. Run it through
## ci/godot-smoke.sh, which also fails on any SCRIPT ERROR in the log.

const DT := 1.0 / 60.0

var failed := 0


func _initialize() -> void:
	await process_frame
	# A script error aborts `_run`, which then returns false instead of true.
	if not _run():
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

	var start: Vector3 = main.car().position
	check(absf(start.x) < 0.01 and start.y > 0.3, "starts resting at the origin: %s" % start)

	var frame := {}
	for i in 180:
		frame = main.drive(DT, 1.0, 0.0, 0.0)
	var ahead: Vector3 = main.car().position
	check(frame.tick == 180, "one tick per frame: %s" % frame.tick)
	check(ahead.x > start.x + 5.0, "moved forward: %s" % ahead)
	check(absf(ahead.z) < 0.5, "went straight: %s" % ahead)
	check(not main.hud_text().begins_with("0 km/h"), "HUD shows speed: " + main.hud_text())

	var before: String = main.bridge.snapshot_json()
	main.drive(DT * 0.5, 1.0, 0.0, 0.0)
	check(main.bridge.snapshot_json() == before, "interpolating changes no state")
	check(main.car().position != ahead, "interpolating moves the drawing")

	for i in 60:
		main.drive(DT, 0.3, 0.0, 1.0)
	check(main.car().position.z < ahead.z - 0.2, "steering left goes towards -Z")
	check(main.car().basis.x.z < 0.0, "steering left turns the nose towards -Z")

	main.reset()
	check(absf(main.car().position.x) < 0.01, "reset returns to the start")
	for i in 600:
		frame = main.drive(DT, 1.0, 0.0, 0.0)
	check(frame.collisions > 0, "hits the obstacle ahead")
	check(main.car().position.x < 40.0, "the obstacle stops the car: %s" % main.car().position)

	_check_devices(main)
	_check_failure_can_be_reset(main)

	var physics := main.find_children("*", "CollisionObject3D", true, false)
	check(physics.is_empty(), "no Godot physics on simulated actors: %s" % [physics])
	return true


## Key and gamepad events through the input map into the real `_process`.
func _check_devices(main: Node3D) -> void:
	main.reset()
	_key(KEY_W, true)
	_key(KEY_A, true)
	for i in 120:
		main._process(DT)
	var driven: Vector3 = main.car().position
	check(driven.x > 2.0 and driven.z < -0.2, "W and A drive forward and left: %s" % driven)
	_key(KEY_W, false)
	_key(KEY_A, false)

	main.reset()
	_axis(JOY_AXIS_TRIGGER_RIGHT, 1.0)
	_axis(JOY_AXIS_LEFT_X, 1.0)
	for i in 120:
		main._process(DT)
	driven = main.car().position
	check(driven.x > 2.0 and driven.z > 0.2, "trigger and stick drive forward and right: %s" % driven)
	_axis(JOY_AXIS_TRIGGER_RIGHT, 0.0)
	_axis(JOY_AXIS_LEFT_X, 0.0)


## After a failure the car stops, and the reset key still starts over.
func _check_failure_can_be_reset(main: Node3D) -> void:
	main.reset()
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
	_key(KEY_R, true)
	main._process(DT)
	_key(KEY_R, false)
	check(main.car().position.x < 0.5, "R starts over after a failure: %s" % main.car().position)
	check(not main.hud_text().begins_with("SMOKE"), "the HUD recovers: " + main.hud_text())
	main.set_process(false)


func _key(key: Key, pressed: bool) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = key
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
