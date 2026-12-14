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
	await _check_traffic(main)
	_check_back_to_menu(main)
	_check_installing(main)
	await _check_recording(main)
	await _check_traffic_refused_in_replay(main)
	await _check_traffic_on_the_grid(main)

	var physics := main.find_children("*", "CollisionObject3D", true, false)
	check(physics.is_empty(), "no Godot physics on simulated actors: %s" % [physics])
	return true


## The three hand-picked vehicles come first, then the 32 drivable catalogue
## vehicles under a header per class; nothing shows an id or a maker.
func _check_vehicle_menu(main: Node3D) -> void:
	var menu = main.menu
	var ids: Array = menu.vehicle_ids()
	check(ids.size() == 35, "lists 35 vehicles: %d" % ids.size())
	check(ids.slice(0, 3) == ["sedan", "compact", "van"], "hand-picked first: %s" % [ids.slice(0, 3)])
	var core: Dictionary = JSON.parse_string(main.bridge.request(JSON.stringify({"op": "list_vehicles"})))
	var core_ids := []
	for vehicle: Dictionary in core.result.vehicles:
		core_ids.append(vehicle.id)
	var sorted_ids := ids.duplicate()
	sorted_ids.sort()
	core_ids.sort()
	check(sorted_ids == core_ids, "the menu lists what list_vehicles returns")
	var option: OptionButton = menu.vehicle_option
	var headers := PackedStringArray()
	var labels := PackedStringArray()
	for i in option.item_count:
		if option.is_item_separator(i):
			headers.append(option.get_item_text(i))
		else:
			labels.append(option.get_item_text(i))
	check(headers == PackedStringArray(["Vehículos básicos", "Car", "Suv", "Pickup", "Van", "Truck"]),
		"one header per class, the hand-picked group first: %s" % [headers])
	check(option.is_item_separator(0), "the list opens with a header")
	check(labels.slice(0, 3) == PackedStringArray(["Berlina", "Compacto", "Furgoneta"]), "hand-picked names")
	var catalogue: Dictionary = JSON.parse_string(main.bridge.request(JSON.stringify({"op": "list_vehicle_catalogue"})))
	var shown: PackedStringArray = (" ".join(labels) + " " + " ".join(headers)).to_lower().split(" ", false)
	for row: Dictionary in catalogue.result.vehicles:
		# The blueprint id (provenance) names a maker and a model: never shown.
		var maker: String = row.provenance.split(".")[1]
		check(not shown.has(maker), "%s not shown" % maker)
		check(ids.has(row.id) == row.drivable, "%s listed only if drivable" % row.id)
	check(menu.vehicle_id() == "sedan", "the default vehicle: " + menu.vehicle_id())
	check(option.get_item_tooltip(option.selected).contains(" kg"), "size and mass on the tooltip")


## The menu offers what the core lists, and its button starts a drive.
func _check_menu(main: Node3D) -> void:
	var menu = main.menu
	check(menu.visible, "the game opens on the menu")
	check(main.bridge.snapshot_json() == "", "no world runs in the menu")
	check(menu.map_ids() == ["carsym-circuit"], "lists the included map: %s" % [menu.map_ids()])
	_check_vehicle_menu(main)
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
	for i in main.menu.vehicle_option.item_count:
		if main.menu.vehicle_option.get_item_metadata(i) == "van":
			main.menu.vehicle_option.select(i)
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

## Traffic and signals on the circuit: what is drawn is what the core reports.
func _check_traffic(main: Node3D) -> void:
	main.reset()
	check(not main.traffic_on() and main.traffic_view() == null, "no traffic at first")
	check(not main.hud_text().contains("Tráfico"), "the plain HUD says nothing of traffic: " + main.hud_text())
	check(not main.hud_text().contains("Mando"), "nor does it show the help: " + main.hud_text())
	main.set_details(true)
	check(main.hud_text().contains("Tráfico: desactivado") and main.hud_text().contains("Esc menú"), "F1 details: " + main.hud_text())
	main.drive(DT, 1.0, 0.0, 0.0)
	await _tap(main, KEY_T)
	check(main.traffic_on(), "T switches traffic on")
	var view = main.traffic_view()
	check(view != null and view.vehicle_count() >= 37, "the default 40 vehicles")
	check(view.signal_count() >= 3, "signals at the T junction: %d" % view.signal_count())
	check(view.plan_source() == "synthetic", "the plans say they are synthetic")
	for i in 300:
		main.drive(DT, 0.0, 0.0, 0.0)
	_compare_with_core(main, 40)
	main.set_details(false)
	var short: String = main.hud_text()
	check(short.contains("SINTÉTICOS") and short.split("\n").size() == 2, "the plain HUD keeps one traffic line, synthetic plans said: " + short)
	main.set_details(true)
	var hud: String = main.hud_text()
	check(hud.contains("Tráfico: %d coches" % view.vehicle_count()), "HUD count: " + hud)
	check(hud.contains("modo synthetic"), "HUD signal mode: " + hud)
	check(hud.contains("SINTÉTICOS"), "HUD says the plans are synthetic: " + hud)
	check(hud.contains("Hora 08:"), "HUD shows the time of day: " + hud)
	check(hud.contains("demanda 100 %"), "HUD shows the demand factor: " + hud)
	check(hud.contains("perfil: estimate"), "HUD says the profile is an estimate: " + hud)

	await _tap(main, KEY_BRACKETRIGHT)
	check(main.traffic_count() == 50 and main.traffic_view().vehicle_count() >= 47, "] adds ten")
	for i in 120:
		main.drive(DT, 0.0, 0.0, 0.0)
	_compare_with_core(main, 50)
	await _tap(main, KEY_BRACKETLEFT)
	await _tap(main, KEY_BRACKETLEFT)
	check(main.traffic_view().vehicle_count() >= 27, "[ removes ten: %d" % main.traffic_view().vehicle_count())
	# More than the circuit holds: the core says no, the old traffic stays.
	main.change_traffic(100000)
	check(main.traffic_count() == 30 and main.traffic_view().vehicle_count() >= 27, "refused: kept")
	print("REFUSAL SHOWN: ", main.hud_text().split("\n")[-1])
	check(main.hud_text().split("\n")[-1].length() > 20, "the core's reason shows")
	main.change_traffic(-100000)
	check(main.traffic_count() == 1, "never below one vehicle: %d" % main.traffic_count())
	main.change_traffic(29)

	# R starts the same world again, with its traffic.
	await _tap(main, KEY_R)
	check(main.traffic_on() and main.traffic_view().vehicle_count() >= 27, "R keeps the traffic")
	# Recording is not possible while there is traffic, and says so.
	await _tap(main, KEY_G)
	check(main.hud_text().contains("No se pudo guardar"), "G with traffic: " + main.hud_text())

	await _tap(main, KEY_T)
	check(not main.traffic_on() and main.traffic_view() == null, "T switches traffic off")
	var gone: Dictionary = JSON.parse_string(main.bridge.request(JSON.stringify(
		{"op": "get_traffic", "session_id": main.bridge.session_id()}
	)))
	check(not gone.ok, "the new world has no traffic")
	var saved: Dictionary = JSON.parse_string(main.bridge.request(JSON.stringify(
		{"op": "save_recording", "session_id": main.bridge.session_id()}
	)))
	check(saved.ok, "recording works again without traffic: %s" % [saved])

	# A new map clears traffic.
	await _tap(main, KEY_T)
	check(main.traffic_on(), "on again")
	main.open_menu()
	check(main.traffic_view() == null and not main.traffic_on(), "the menu clears the traffic")
	main.menu.drive_button.pressed.emit()
	check(main.traffic_view() == null and not main.traffic_on(), "a new drive starts without it")
	await _tap(main, KEY_T)
	await _tap(main, KEY_R)
	await _tap(main, KEY_T)
	check(main.traffic_view() == null, "off again")


## The drawn vehicles and signal lamps match `get_traffic` of the core.
func _compare_with_core(main: Node3D, count: int) -> void:
	var view = main.traffic_view()
	var reply: Dictionary = JSON.parse_string(main.bridge.request(JSON.stringify(
		{"op": "get_traffic", "session_id": main.bridge.session_id()}
	)))
	check(reply.ok, "get_traffic: %s" % [reply])
	var core: Dictionary = reply.result
	# A vehicle that reaches a dead end is replaced a step later, so the core may
	# briefly hold a few fewer than asked for; what is drawn is what it holds.
	# On a crowded map (1000 or more on this grid) replacements find room less
	# often, so the shortfall grows: up to a tenth is accepted and reported.
	var slack := maxi(3, count / 10)
	check(core.vehicles.size() <= count and core.vehicles.size() >= count - slack,
		"the core has about %d vehicles: %d" % [count, core.vehicles.size()])
	check(view.vehicle_count() == core.vehicles.size(), "drawn %d, core %d" % [
		view.vehicle_count(), core.vehicles.size()
	])
	check(view.signal_count() == core.signals.size(), "signals drawn %d, core %d" % [
		view.signal_count(), core.signals.size()
	])
	var moving := 0
	var worst := 0.0
	for i in mini(view.vehicle_count(), core.vehicles.size()):
		var vehicle: Dictionary = core.vehicles[i]
		var pose := view.vehicle_pose(i) as Transform3D
		var want := Vector3(vehicle.pose.x, vehicle.pose.z, -vehicle.pose.y)
		worst = maxf(worst, pose.origin.distance_to(want))
		var nose := pose.basis.x.normalized()
		var heading := Vector3(cos(vehicle.pose.yaw), 0.0, -sin(vehicle.pose.yaw))
		worst = maxf(worst, nose.distance_to(heading))
		if vehicle.speed > 0.5:
			moving += 1
	check(worst < 0.01, "positions and headings follow the core, worst %f" % worst)
	check(moving > 0, "some vehicles move: %s" % [core.vehicles.slice(0, 3).map(func(v): return v.speed)])
	var wanted := {"green": 0, "amber": 1, "red": 2}
	var states: PackedByteArray = view.signal_states()
	for i in core.signals.size():
		var state: int = wanted[core.signals[i].state]
		check(states[i] == state, "signal %d shows %d, core %s" % [i, states[i], core.signals[i].state])
		check(view.lit_lamp(i) == state, "lamp %d lit %d, core %s" % [i, view.lit_lamp(i), core.signals[i].state])
		check(core.signals[i].plan_source == "synthetic", "plan_source synthetic")


## Traffic is not part of a recording: the core refuses and the HUD says why.
func _check_traffic_refused_in_replay(main: Node3D) -> void:
	check(main.hud_text().contains("Reproducción"), "still watching the replay")
	await _tap(main, KEY_T)
	check(main.traffic_view() == null and not main.traffic_on(), "no traffic in a replay")
	var hud: String = main.hud_text()
	check(hud.contains("replay") or hud.contains("recording") or hud.contains("reproduc"),
		"the core's message is shown: " + hud)
	check(main.is_inside_tree() and not main._failed, "and nothing broke")


## Up to 1500 vehicles (the most the grid holds) and the signals of 25 junctions
## on the 4x4 block grid, with the
## time one frame takes in this headless run (it prints it; it asserts nothing).
func _check_traffic_on_the_grid(main: Node3D) -> void:
	var package := OS.get_environment("SMOKE_GRID")
	check(not package.is_empty(), "SMOKE_GRID is set")
	main.open_menu()
	check(main.install_map(package), "the grid installs")
	check(main.menu.map_id() == "synthetic-grid", "and is selected: " + main.menu.map_id())
	main.menu.drive_button.pressed.emit()
	check(not main.menu.visible, "drives on the grid")
	var baseline := Time.get_ticks_usec()
	for i in 600:
		main.drive(DT, 0.0, 0.0, 0.0)
	print("PERF grid, no traffic: %.3f ms per 60 Hz frame (headless)" % [
		float(Time.get_ticks_usec() - baseline) / 600.0 / 1000.0
	])
	await _tap(main, KEY_T)
	check(main.traffic_view() != null, "traffic on the grid: " + main.hud_text())
	for count in [100, 200, 1000, 1500]:
		main.change_traffic(count - main.traffic_count())
		var view = main.traffic_view()
		check(view != null and view.vehicle_count() >= count - maxi(3, count / 10), "%d vehicles" % count)
		for i in 60:
			main.drive(DT, 0.0, 0.0, 0.0)
		var start := Time.get_ticks_usec()
		var frames := 600
		for i in frames:
			main.drive(DT, 0.0, 0.0, 0.0)
		var average := float(Time.get_ticks_usec() - start) / frames / 1000.0
		print("PERF grid, %d vehicles, %d signals: %.3f ms per 60 Hz frame (headless)" % [
			count, view.signal_count(), average
		])
		_compare_with_core(main, count)
	check(main.traffic_view().signal_count() >= 20, "signals at the junctions of the grid")
	var seen := {}
	for i in 1500:
		main.drive(DT, 0.0, 0.0, 0.0)
		for state in main.traffic_view().signal_states():
			seen[state] = true
	check(seen.size() >= 2, "signals change colour: %s" % [seen])


## A key press in a frame of its own: `is_action_just_pressed` counts frames.
func _tap(main: Node3D, key: Key) -> void:
	await process_frame
	_press_key(main, key)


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
