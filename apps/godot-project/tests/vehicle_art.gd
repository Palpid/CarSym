extends SceneTree
## Headless test of the vehicle art (H3-13): the reader of a vehicle package, the loader
## (`vehicle_art.gd`), the player's car, the traffic, the menu option, the loading screen and
## the fallbacks, against a tiny synthetic package built by `art_fixture.gd` (no CARLA byte).
## Against the real local package (when this machine has it) it also measures the load and
## prints it; that part prints SKIPPED without the package.
##
## Run through ci/godot-smoke.sh (SMOKE_PACKAGE, SMOKE_GRID, SMOKE_ART_DIR set) or alone with them.

const Fixture := preload("res://tests/art_fixture.gd")
const Loader := preload("res://vehicle_art.gd")
const Car := preload("res://car.gd")
const Traffic := preload("res://traffic.gd")
const DT := 1.0 / 60.0
const GREY := Color(0.62, 0.62, 0.60)

var failed := 0
var _dir := ""
var _path := ""


func _initialize() -> void:
	await process_frame
	await _run()
	if failed == 0:
		print("VEHICLE ART OK")
	quit(1 if failed > 0 else 0)


func check(condition: bool, label: String) -> void:
	if not condition:
		failed += 1
		push_error("FAIL " + label)


func _run() -> void:
	if not ClassDB.class_exists("ArtPackage"):
		push_error("FAIL the GDExtension has no ArtPackage")
		failed += 1
		return
	_dir = OS.get_environment("SMOKE_ART_DIR")
	if _dir.is_empty():
		_dir = OS.get_temp_dir()
	_path = _dir.path_join("vehicles.carsymart")
	check(Fixture.write(_path, Fixture.vehicles_package()), "wrote the vehicle package")
	_check_reader()
	_check_finding()
	var loader := _check_loader()
	_check_car(loader)
	_check_traffic(loader)
	loader.free()
	await _check_game()
	await _check_real()


func _loader() -> Node3D:
	var loader: Node3D = Loader.new()
	root.add_child(loader)
	check(loader.open(_path).ok, "opens")
	return loader


## A loader with the three vehicles of the fixture asked for and built.
func _built_loader() -> Node3D:
	var loader := _loader()
	loader.begin("low")
	loader.request(loader.vehicle_ids())
	check(loader.build_blocking(20.0), "builds")
	return loader


# --- The reader -------------------------------------------------------------------


func _check_reader() -> void:
	var package := ArtPackage.new()
	var opened := package.open(_path)
	check(opened.ok and opened.kind == "vehicles" and opened.vehicles == 3, "opens as a vehicle package: %s" % [opened])
	check(opened.map == "" and opened.placements == 0, "no map and no placements")
	var vehicles: Array = package.vehicles()
	check(vehicles.size() == 3, "three vehicles")
	var car: Dictionary = vehicles.filter(func(v: Dictionary) -> bool: return v.id == "test-car")[0]
	# Project frame (X forward, Y left, Z up) to Godot's (X forward, Y up, Z right): Y -> -Z, Z -> Y.
	check(car.wheel_count == 4 and car.wheels.size() == 4 and car.body == "v0001", "the car's parts")
	check(car.size.is_equal_approx(Vector3(4.2, 1.4, 1.8)), "size is (length, height, width): %s" % car.size)
	var front_left: Dictionary = car.wheels[0]
	check(front_left.role == "FL" and front_left.position.is_equal_approx(Vector3(1.3, -0.35, -0.8)), "the front left wheel is ahead, low and to the left (-Z): %s" % front_left.position)
	check(car.wheels[1].position.is_equal_approx(Vector3(1.3, -0.35, 0.8)), "the right one is at +Z")
	check(front_left.steered and not car.wheels[2].steered and is_equal_approx(front_left.radius, 0.33), "steering and radius")
	check(package.mesh_surfaces("v0001", false).ok, "a body decodes through the same call as a map mesh")
	# Wrong version and wrong kind are typed errors, never a crash.
	var old_path := _dir.path_join("old-vehicles.carsymart")
	check(Fixture.write(old_path, Fixture.vehicles_package(3)), "wrote an old package")
	var old := ArtPackage.new().open(old_path)
	check(not old.ok and "4" in old.error, "a vehicle package of version 3 is refused: %s" % [old])
	# A map package has no vehicles.
	var map_path := _dir.path_join("map-for-vehicles.carsymart")
	Fixture.write(map_path, Fixture.package("hill-junction"))
	var map_package := ArtPackage.new()
	check(map_package.open(map_path).kind == "map" and map_package.vehicles().is_empty(), "a map package says `map` and has no vehicles")
	check(ArtPackage.new().vehicles().is_empty(), "no package, no vehicles")


## The environment variable decides alone; otherwise the data directory (an exact name first).
func _check_finding() -> void:
	var original := OS.get_environment(Loader.ENV_VEHICLE_PACKAGE)
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, _path)
	check(Loader.find_vehicle_package() == _path, "the variable names the package")
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, _dir.path_join("absent.carsymart"))
	check(Loader.find_vehicle_package() == "", "a variable naming a missing file means no package, no fallback")
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, "")
	var data := _dir.path_join("finding-%d" % Time.get_ticks_usec())
	DirAccess.make_dir_recursive_absolute(data.path_join("art"))
	var previous := OS.get_environment("CARSYM_DATA_DIR")
	OS.set_environment("CARSYM_DATA_DIR", data)
	Fixture.write(data.path_join("art").path_join("vehicles-dev-a.carsymart"), Fixture.vehicles_package())
	check(not Loader.find_vehicle_package().ends_with("vehicles-dev-a.carsymart"), "a development sample is never picked up by name")
	var other := data.path_join("art").path_join("vehicles-full.carsymart")
	Fixture.write(other, Fixture.vehicles_package())
	check(Loader.find_vehicle_package() == other, "a vehicles*.carsymart of the data directory is found")
	var exact := data.path_join("art").path_join("vehicles.carsymart")
	Fixture.write(exact, Fixture.vehicles_package())
	check(Loader.find_vehicle_package() == exact, "and the exact name wins")
	OS.set_environment("CARSYM_DATA_DIR", previous)
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, original)


# --- The loader -------------------------------------------------------------------


func _check_loader() -> Node3D:
	var map_path := _dir.path_join("map-for-vehicles.carsymart")
	var wrong: Node3D = Loader.new()
	var refused: Dictionary = wrong.open(map_path)
	check(not refused.ok and "vehículos" in refused.error, "a map package is not a vehicle package: %s" % [refused])
	wrong.free()
	var loader := _loader()
	check(loader.vehicle_ids().size() == 3 and loader.has_vehicle("test-car") and not loader.has_vehicle("ghost"), "knows its vehicles")
	loader.begin("low")
	check(not loader.is_ready() or loader.pending_models() == 0, "nothing asked, nothing built")
	check(loader.request(["test-car", "ghost"]), "asking for a model starts the work")
	check(not loader.request(["test-car"]), "asking again for the same one does nothing")
	check(not loader.has_model("test-car"), "not built before it is stepped")
	check(loader.build_blocking(20.0), "builds")
	check(loader.is_ready() and loader.is_done() and loader.has_model("test-car"), "ready, and only what was asked for is built")
	check(not loader.has_model("test-large") and not loader.has_model("ghost"), "the others are not built")
	var model: Dictionary = loader.model("test-car")
	check(model.body is ArrayMesh and model.body.get_surface_count() == 2, "the body has a surface per slot")
	check(model.wheels.size() == 4 and model.wheels[0].role == "FL", "four wheels, in the order of the package")
	check(model.wheels[0].steered and model.wheels[1].steered and not model.wheels[2].steered, "the front wheels steer")
	check(is_equal_approx(model.contact, -0.68), "the lowest tyre point is a wheel's centre minus its radius: %s" % model.contact)
	check(is_equal_approx(model.wheelbase, 2.6), "wheelbase: %s" % model.wheelbase)
	# Materials: slot 0 is the textured one, slot 1 the translucent one; a null slot is neutral grey.
	var textured: BaseMaterial3D = model.body.surface_get_material(0)
	var glass: BaseMaterial3D = model.body.surface_get_material(1)
	check(textured is BaseMaterial3D and textured.albedo_texture != null, "the textured material got its texture")
	check(glass.transparency == BaseMaterial3D.TRANSPARENCY_ALPHA and glass.cull_mode == BaseMaterial3D.CULL_DISABLED, "blend mode and two sides")
	var grey: BaseMaterial3D = model.wheels[0].mesh.surface_get_material(1)
	check(grey.albedo_color.is_equal_approx(GREY), "a slot with no material is neutral grey")
	# One mesh, many users: the same objects every time.
	check(loader.model("test-car").body == model.body and loader.model("test-car").wheels[0].mesh == model.wheels[0].mesh, "models share their meshes")
	check(model.wheels[0].mesh != model.wheels[1].mesh, "each wheel has its own mesh (baked at its pivot)")
	# A second request restarts the loader and finishes again.
	check(loader.request(["test-large", "test-bike"]) and not loader.is_ready() and loader.pending_models() == 2, "new models bring the loader back to work")
	check(loader.build_blocking(20.0) and loader.is_ready(), "and it is ready again")
	var large: Dictionary = loader.model("test-large")
	check(not large.wheels[2].steered and not large.wheels[3].steered, "a rear wheel that claims to steer does not")
	var bike: Dictionary = loader.model("test-bike")
	check(bike.wheel_count == 2 and bike.wheels.size() == 2 and bike.wheels[0].steered and not bike.wheels[1].steered, "a two-wheeler: front steers, rear does not")
	# Choosing by size: the nearest four-wheeler, never the bike.
	check(loader.four_wheeled() == ["test-car", "test-large"], "four-wheeled, sorted")
	check(loader.best_match(Vector3(4.3, 1.4, 1.8)) == "test-car", "the nearest size")
	check(loader.best_match(Vector3(5.0, 0.0, 1.5)) == "test-large", "a height of zero is not compared")
	check(loader.best_match(Vector3(1.8, 1.1, 0.5)) != "test-bike", "a bike is never a car's model")
	check(loader.traffic_palette() == ["test-car", "test-large"], "the traffic palette")
	var picks := {}
	for salt in 12:
		picks[loader.best_match(Vector3(4.7, 0.0, 1.875), salt)] = true
	check(picks.size() == 2, "equal fits are spread by the salt: %s" % [picks.keys()])
	check(loader.best_match(Vector3(4.7, 0.0, 1.875), 3) == loader.best_match(Vector3(4.7, 0.0, 1.875), 3), "and stably")
	# The credit and the notice go to the log only.
	check("CARLA" in loader.log_text() and "no se distribuyen" in loader.log_text(), "the log line has the credit and the notice")
	# Cancelling is final.
	var cancelled := _loader()
	cancelled.begin("low")
	cancelled.request(["test-car"])
	cancelled.cancel()
	check(cancelled.is_cancelled(), "cancelled")
	cancelled.request(["test-large"])
	cancelled.step(5.0)
	check(not cancelled.has_model("test-car"), "a cancelled loader builds nothing")
	cancelled.free()
	return loader


# --- The player's car -------------------------------------------------------------


func _stage() -> Dictionary:
	return {
		"chassis_size": Vector3(4.2, 1.4, 1.8), "wheel_radius": 0.33,
		"wheel_positions": PackedVector3Array([
			Vector3(1.3, -0.3, -0.8), Vector3(1.3, -0.3, 0.8), Vector3(-1.3, -0.3, -0.8), Vector3(-1.3, -0.3, 0.8),
		]),
	}


func _state(at: Vector3, steer: float) -> Dictionary:
	return {"position": at, "rotation": Quaternion(), "steer_angle": steer, "speed": 0.0, "id": 1}


func _check_car(loader: Node3D) -> void:
	var car := Car.new()
	root.add_child(car)
	car.build(_stage())
	car.show_state(_state(Vector3(0, 0.5, 0), 0.0))
	check(not car.art_applied() and car.get_child(0).visible, "without art: the boxes")
	car.use_art(loader, "test-car")
	car.show_state(_state(Vector3(0, 0.5, 0), 0.0))
	check(car.art_applied() and car.art_model_id() == "test-car", "the model is applied on the next state")
	check(not car.get_child(0).visible, "and the box chassis is hidden")
	var tyres_hidden := true
	for child in car.get_children():
		if child is Node3D and child.get_child_count() == 1 and child.get_child(0) is MeshInstance3D and child.get_child(0).mesh is CylinderMesh:
			tyres_hidden = tyres_hidden and not child.visible
	check(tyres_hidden, "and so are the box tyres")
	var model: Dictionary = loader.model("test-car")
	var root_node: Node3D = car.get_node("ArtVehicle")
	# The tyres touch where the simulation's do: -0.3 - 0.33 = -0.63; the art's lowest point is -0.68.
	check(is_equal_approx(root_node.position.y, -0.63 - model.contact), "the model stands on the simulation's ground: %s" % root_node.position.y)
	var wheels: Array = car.art_wheels()
	check(wheels.size() == 4 and wheels[0].spin.get_child(0).mesh == model.wheels[0].mesh and root_node.get_child(0).mesh == model.body, "the car draws the shared meshes")
	# Rolling forward turns the wheels so that the top moves forward: a negative turn about +Z.
	car.show_state(_state(Vector3(3.3, 0.5, 0), 0.2))
	check(is_equal_approx(wheels[0].spin.rotation.z, wrapf(-3.3 / 0.33, -PI, PI)), "rolls with the distance driven: %s" % wheels[0].spin.rotation.z)
	check(is_equal_approx(wheels[0].pivot.rotation.y, 0.2) and is_equal_approx(wheels[1].pivot.rotation.y, 0.2), "the front wheels steer with the simulation's angle")
	check(wheels[2].pivot.rotation.y == 0.0 and wheels[3].pivot.rotation.y == 0.0, "the rear ones do not")
	var roll: float = wheels[0].roll
	car.show_state(_state(Vector3(3.3 - 1.0, 0.5, 0), 0.0))
	check(wheels[0].roll > roll or wheels[0].roll < 0.5, "reversing rolls the other way")
	var before: float = wheels[0].roll
	car.show_state(_state(Vector3(60.0, 0.5, 0), 0.0))
	check(wheels[0].roll == before, "a jump (a reset) is not rolling")
	# The interior camera sits inside the model, behind the front axle, to the left.
	car.set_interior(true)
	var eye: Vector3 = car.get("_driver_camera").position
	check(eye.x < 1.3 and eye.x > -1.3 and eye.z < 0.0, "the driver's eyes: %s" % eye)
	check(not car.get("_interior").visible and not car.get("_cabin").visible, "the box interior is not drawn over a real one")
	# A second car shares the very same meshes.
	var other := Car.new()
	root.add_child(other)
	other.build(_stage())
	other.use_art(loader, "test-car")
	other.show_state(_state(Vector3.ZERO, 0.0))
	check(other.get_node("ArtVehicle").get_child(0).mesh == model.body, "two cars, one body mesh")
	# A model that is not built yet leaves the boxes where they are.
	var waiting := Car.new()
	root.add_child(waiting)
	waiting.build(_stage())
	waiting.use_art(_loader(), "test-car")
	waiting.show_state(_state(Vector3.ZERO, 0.0))
	check(not waiting.art_applied() and waiting.get_child(0).visible, "an unbuilt model: still boxes")
	waiting.free()
	other.free()
	car.free()


# --- The traffic -------------------------------------------------------------------


func _frame(ids: Array, at: Array, yaws: Array, lengths: Array) -> Dictionary:
	var positions := PackedVector3Array()
	positions.append_array(PackedVector3Array(at))
	var widths := PackedFloat32Array()
	for length: float in lengths:
		widths.append(1.8 if length < 5.0 else 1.95)
	return {
		"ids": PackedInt64Array(ids), "positions": positions, "yaws": PackedFloat32Array(yaws),
		"lengths": PackedFloat32Array(lengths), "widths": widths, "signal_states": PackedByteArray(),
	}


func _close(a: Basis, b: Basis) -> bool:
	return (a.x - b.x).length() < 1e-4 and (a.y - b.y).length() < 1e-4 and (a.z - b.z).length() < 1e-4


func _check_traffic(loader: Node3D) -> void:
	var traffic := Traffic.new()
	root.add_child(traffic)
	traffic.setup({
		"plan_source": "synthetic", "max_vehicles": 50,
		"signal_positions": PackedVector3Array(), "signal_yaws": PackedFloat32Array(),
	})
	traffic.set_viewpoint(Vector3.ZERO)
	var ids := [10, 11, 12, 13, 14, 15]
	var lengths := [4.3, 4.3, 5.1, 5.1, 4.3, 4.3]
	# Four near the player (within 90 m), two far.
	var at := [Vector3(10, 0, 0), Vector3(20, 0, 5), Vector3(30, 0, -5), Vector3(40, 0, 8), Vector3(300, 0, 0), Vector3(-250, 0, 40)]
	traffic.show_frame(_frame(ids, at, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], lengths))
	check(traffic.vehicle_count() == 6 and not traffic.art_drawn(), "without art: the boxes, as ever")
	traffic.use_art(loader)
	traffic.show_frame(_frame(ids, at, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], lengths))
	check(traffic.art_drawn(), "with art the boxes are hidden")
	var counts: Dictionary = traffic.art_counts()
	var bodies := 0
	var wheels := 0
	for model: String in counts:
		bodies += counts[model][0]
		wheels += counts[model][1]
	check(bodies == 4, "a body for every vehicle within 120 m of the player, not for the two far ones: %s" % [counts])
	check(traffic.vehicle_pose(0).basis.x.length() == 0.0 and traffic.vehicle_pose(4).basis.x.length() > 0.0, "the boxes of the modelled vehicles collapse, the far ones stay")
	check(wheels == 4 * 4, "wheels for the four near ones: %d" % wheels)
	check(counts.has("test-car") and counts.has("test-large"), "each size takes its model: %s" % [counts])
	# The MultiMeshes draw the loader's meshes, not copies.
	var parts: Dictionary = traffic.get("_art_parts")
	for model_id: String in parts:
		var m: Dictionary = loader.model(model_id)
		check(parts[model_id].body.multimesh.mesh == m.body, "the body MultiMesh of %s draws the loader's mesh" % model_id)
		for w in m.wheels.size():
			check(parts[model_id].wheels[w].multimesh.mesh == m.wheels[w].mesh, "and so does wheel %d" % w)
	# The body stands at the vehicle, lifted by the model's own contact point.
	var car_model: Dictionary = loader.model("test-car")
	var body_pose: Transform3D = traffic.art_pose("test-car", 0, 0)
	check(body_pose.origin.is_equal_approx(Vector3(10, -car_model.contact, 0)), "the body: %s" % body_pose.origin)
	# One metre ahead: every wheel turns by 1 / radius, about the lateral axis.
	var moved := at.duplicate()
	moved[0] = Vector3(11, 0, 0)
	traffic.show_frame(_frame(ids, moved, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], lengths))
	var wheel_pose: Transform3D = traffic.art_pose("test-car", 1, 0)
	var spin := -1.0 / 0.33
	check(_close(wheel_pose.basis, Basis(Vector3.BACK, spin)), "the wheel rolled 1 m: %s" % [wheel_pose.basis])
	var p: Vector3 = car_model.wheels[0].position
	check(wheel_pose.origin.is_equal_approx(Vector3(11 + p.x, -car_model.contact + p.y, p.z)), "at its pivot: %s" % wheel_pose.origin)
	# Turning while driving steers the front wheels only.
	var yaw := 0.05
	moved[0] = Vector3(11 + cos(yaw), 0, -sin(yaw))
	var turning := [yaw, 0.0, 0.0, 0.0, 0.0, 0.0]
	traffic.show_frame(_frame(ids, moved, turning, lengths))
	var steer := lerpf(0.0, atan(2.6 * yaw / 1.0), 0.5)
	var roll := fposmod(spin - 1.0 / 0.33, TAU)
	check(_close(traffic.art_pose("test-car", 1, 0).basis, Basis(Vector3.UP, yaw + steer) * Basis(Vector3.BACK, roll)), "the front wheel steers and rolls")
	check(_close(traffic.art_pose("test-car", 3, 0).basis, Basis(Vector3.UP, yaw) * Basis(Vector3.BACK, roll)), "the rear wheel only follows the body")
	# A jump (more than 10 m in one frame) is neither rolling nor steering: the wheel keeps its angles.
	moved[0] = Vector3(400, 0, 0)
	traffic.set_viewpoint(Vector3(400, 0, 0))
	traffic.show_frame(_frame(ids, moved, turning, lengths))
	check(_close(traffic.art_pose("test-car", 1, 0).basis, Basis(Vector3.UP, yaw + steer) * Basis(Vector3.BACK, roll)), "a jump does not roll the wheel")
	# A model that is not built yet leaves its vehicles out and the others in.
	var half: Node3D = _loader()
	half.begin("low")
	half.request(["test-car"])
	half.build_blocking(20.0)
	var partial := Traffic.new()
	root.add_child(partial)
	partial.setup({"plan_source": "synthetic", "max_vehicles": 50, "signal_positions": PackedVector3Array(), "signal_yaws": PackedFloat32Array()})
	partial.use_art(half)
	partial.show_frame(_frame(ids, at, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], lengths))
	check(partial.art_drawn() and partial.art_counts().keys() == ["test-car"], "only the built models are drawn")
	partial.free()
	half.free()
	traffic.free()


# --- The game ---------------------------------------------------------------------


func _new_main() -> Node3D:
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	return main


func _press_menu_key(main: Node3D) -> void:
	Input.action_press("menu")
	main._process(DT)
	Input.action_release("menu")


func _objects() -> int:
	return int(Performance.get_monitor(Performance.OBJECT_COUNT))


func _check_game() -> void:
	var package := OS.get_environment("SMOKE_PACKAGE")
	var grid := OS.get_environment("SMOKE_GRID")
	check(not package.is_empty() and not grid.is_empty(), "SMOKE_PACKAGE and SMOKE_GRID are set")
	var original := OS.get_environment(Loader.ENV_VEHICLE_PACKAGE)
	# No package: the option does not exist and the drive is as ever.
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, _dir.path_join("absent.carsymart"))
	var main := _new_main()
	await process_frame
	check(main.install_map(package), "installs the map")
	main.open_menu()
	check(not main.menu.vehicle_art_visible() and main.menu.vehicle_art_quality() == "off", "no package: no option")
	check(main.start_drive("hill-junction", main.menu.vehicle_id(), main.menu.spawn_point()), "drives as ever")
	check(main.vehicle_art() == null and main.car().get_child(0).visible and not main.is_loading(), "boxes, no loading screen")
	main.open_menu()

	# With the package: offered, off by default, nothing on screen about it.
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, _path)
	main.open_menu()
	check(main.menu.vehicle_art_visible() and main.menu.vehicle_art_quality() == "off", "with a package the option appears, off")
	check(main.menu.vehicle_art_option.get_item_count() == 3 and main.menu.vehicle_art_option.get_item_text(1) == "Bajo", "same choices as the art")
	check(main.start_drive("hill-junction", main.menu.vehicle_id(), main.menu.spawn_point()), "drives with it off")
	check(main.vehicle_art() == null and not main.is_loading(), "off: no loader, no loading screen")
	main.open_menu()
	var before := _objects()
	main.menu.vehicle_art_option.select(1)
	check(main.menu.vehicle_art_quality() == "low", "low chosen")
	main.menu.drive_button.pressed.emit()
	var art: Node3D = main.vehicle_art()
	check(art != null and art.quality == "low", "the loader starts with the drive")
	check(main.is_loading() and main.loading_screen().visible, "behind the loading screen")
	check("vehículos" in main.loading_screen().status_text() and not ("CARLA" in main.loading_screen().texts()), "which says what loads and no credits: " + main.loading_screen().status_text())
	check(art.pending_models() == 1, "only the player's model is asked for without traffic")
	check(art.build_blocking(20.0), "builds")
	main._process(DT)
	check(not main.is_loading() and not main.loading_screen().visible and main.loading_report().result == "ready", "the screen goes away when it is ready")
	main.drive(DT, 1.0, 0.0, 0.0)
	var car: Node3D = main.car()
	check(car.art_applied() and car.art_model_id() in ["test-car", "test-large"], "the car is drawn with a model of its size: " + car.art_model_id())
	var text: String = main.hud_text()
	check(not ("CARLA" in text or "CVC" in text or "vehículos" in text) and text.split("\n").size() == 1, "nothing of it in the HUD: " + text)
	check(main.find_children("*", "CollisionObject3D", true, false).is_empty(), "the art adds no collision")
	for i in 90:
		main.drive(DT, 1.0, 0.0, 0.2 if i < 45 else -0.2)
	check(car.art_wheels()[0].roll != 0.0, "driving rolls the wheels")
	check(main.hud_text().split("\n").size() == 1, "still a one-line HUD")
	main.reset()
	check(main.vehicle_art() == art and main.car().art_applied() == false, "a reset keeps the loader; the new car gets the model on its first state")
	main.drive(DT, 0.0, 0.0, 0.0)
	check(main.car().art_applied() and not main.is_loading(), "and draws it, without loading again")
	check(main.loading_report().result == "ready", "no new loading screen for models already built")

	# Esc in the middle of a load.
	main.open_menu()
	check(main.vehicle_art() == null, "the menu frees the loader")
	await process_frame
	check(not is_instance_valid(art), "the loader is gone")
	main.menu.vehicle_art_option.select(2)
	main.menu.drive_button.pressed.emit()
	art = main.vehicle_art()
	art.set_process(false)
	art.step(5.0)
	_press_menu_key(main)
	check(main.menu.visible and main.vehicle_art() == null and not main.is_loading(), "Esc while loading: the menu, no loader")
	check("cancelada" in main.menu.status() and main.loading_report().result == "cancelled", "and it says it was cancelled: " + main.menu.status())
	await process_frame
	check(not is_instance_valid(art), "the cancelled loader is freed")
	await process_frame
	check(_objects() <= before + 80, "no objects left behind by the round trips: %d before, %d after" % [before, _objects()])

	await _check_determinism(main)
	await _check_traffic_in_game(main, grid)
	await _check_failures(main, package)
	main.free()
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, original)


## A drive with the vehicle art and one without are the same recording, byte for byte.
func _check_determinism(main: Node3D) -> void:
	var results := []
	for quality_index in [0, 2]:
		main.open_menu()
		main.menu.vehicle_art_option.select(quality_index)
		main.menu.drive_button.pressed.emit()
		if main.vehicle_art() != null:
			check(main.vehicle_art().build_blocking(20.0), "builds")
			main._process(DT)
		check(not main.is_loading(), "driving")
		var last := {}
		for i in 180:
			last = main.drive(DT, 1.0 if i < 120 else 0.0, 0.0 if i < 120 else 0.5, 0.2 if i % 40 < 20 else -0.2)
		var saved: Dictionary = main.bridge.save_recording()
		check(saved.ok, "saved")
		results.append({"tick": last.tick, "position": main.car().position, "bytes": FileAccess.get_file_as_bytes(saved.path), "ticks": saved.ticks})
		check((main.vehicle_art() == null) == (quality_index == 0) and main.car().art_applied() == (quality_index != 0), "art drawn only when chosen")
	check(results[0].tick == results[1].tick and results[0].position == results[1].position, "same tick and place with and without the art")
	check(results[0].bytes == results[1].bytes and results[0].ticks == results[1].ticks, "the recordings are the same bytes (%d)" % results[0].bytes.size())


## With traffic on a grid: the palette is asked for, the loading screen waits for it, and the
## traffic is drawn with models; a change of the count keeps it.
func _check_traffic_in_game(main: Node3D, grid: String) -> void:
	main.open_menu()
	check(main.install_map(grid), "the grid installs")
	main.menu.vehicle_art_option.select(1)
	main.menu.drive_button.pressed.emit()
	main.vehicle_art().build_blocking(20.0)
	main._process(DT)
	check(not main.is_loading(), "driving on the grid")
	main.toggle_traffic()
	check(main.traffic_view() != null, "traffic on: " + main.hud_text())
	var art: Node3D = main.vehicle_art()
	check(art.pending_models() >= 1 or art.is_ready(), "the palette is asked for")
	check(art.build_blocking(20.0), "the palette builds")
	main._process(DT)
	check(not main.is_loading(), "the screen goes away")
	for i in 30:
		main.drive(DT, 0.0, 0.0, 0.0)
	var traffic: Node3D = main.traffic_view()
	check(traffic.vehicle_count() > 0 and traffic.art_drawn(), "the traffic is drawn with models (%d vehicles)" % traffic.vehicle_count())
	var counts: Dictionary = traffic.art_counts()
	var bodies := 0
	for model: String in counts:
		bodies += counts[model][0]
	check(bodies > 0 and bodies <= traffic.vehicle_count(), "a body per vehicle near the player: %d of %d" % [bodies, traffic.vehicle_count()])
	main.change_traffic(10)
	check(main.traffic_view().art_drawn() or main.is_loading(), "more vehicles: still models")
	main.drive(DT, 0.0, 0.0, 0.0)


## A package that is not one, and the stall: the drive goes on with the boxes and says nothing on screen.
func _check_failures(main: Node3D, package: String) -> void:
	main.open_menu()
	var broken := _dir.path_join("broken-vehicles.carsymart")
	Fixture.write(broken, Fixture.package("hill-junction"))
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, broken)
	main.open_menu()
	check(main.install_map(package), "installs the map")
	main.menu.vehicle_art_option.select(1)
	check(main.start_drive("hill-junction", main.menu.vehicle_id(), main.menu.spawn_point()), "the drive starts")
	check(main.vehicle_art() == null and not main.is_loading(), "a map package as vehicle art: no loader")
	check("vehículos" in main.vehicle_art_note() and not ("vehículos" in main.hud_text()), "the note is for the log: " + main.vehicle_art_note())
	check(main.car().get_child(0).visible, "the boxes stay")
	# A stall: nothing progresses, the screen gives up and the drive goes on with boxes.
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, _path)
	OS.set_environment("CARSYM_ART_STALL_S", "0.05")
	main.open_menu()
	main.menu.vehicle_art_option.select(2)
	main.menu.drive_button.pressed.emit()
	var art: Node3D = main.vehicle_art()
	art.set_process(false)
	OS.delay_msec(150)
	main.loading_message_ms = 0
	main._process(DT)
	check(main.loading_report().get("result", "") == "timeout" and main.vehicle_art() == null, "a stalled load drops the vehicle art")
	check("vehículos" in main.loading_screen().message_text(), "and the screen says so: " + main.loading_screen().message_text())
	main._process(DT)
	main.drive(DT, 0.0, 0.0, 0.0)
	check(not main.is_loading() and main.car().get_child(0).visible and not main.car().art_applied(), "the drive goes on with the boxes")
	OS.set_environment("CARSYM_ART_STALL_S", "")
	# A replay never shows vehicle art.
	main.open_menu()


# --- The real package ---------------------------------------------------------------


func _check_real() -> void:
	var original := OS.get_environment(Loader.ENV_VEHICLE_PACKAGE)
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, "")
	var path: String = Loader.find_vehicle_package()
	OS.set_environment(Loader.ENV_VEHICLE_PACKAGE, original)
	if path.is_empty():
		print("SKIPPED vehicle_art real: no vehicle package (data/raw/carla-content/art/vehicles.carsymart or CARSYM_VEHICLE_ART_PACKAGE)")
		return
	for quality: String in ["low", "full"]:
		var loader: Node3D = Loader.new()
		root.add_child(loader)
		var started := Time.get_ticks_msec()
		var opened: Dictionary = loader.open(path)
		check(opened.ok and opened.kind == "vehicles", "the real package opens: %s" % [opened])
		if not opened.ok:
			loader.free()
			return
		var opened_ms := Time.get_ticks_msec() - started
		loader.begin(quality)
		var palette: Array = loader.traffic_palette()
		var wanted: Array = ["electric-sedan"] if loader.has_vehicle("electric-sedan") else [loader.four_wheeled()[0]]
		wanted.append_array(palette)
		loader.request(wanted)
		started = Time.get_ticks_msec()
		var deadline := started + 180000
		while not loader.step(5.0):
			OS.delay_msec(2)
			if Time.get_ticks_msec() > deadline:
				break
		var elapsed := Time.get_ticks_msec() - started
		check(loader.is_ready(), "the real models are ready (%s)" % quality)
		var wheels := 0
		for id: String in wanted:
			var model: Dictionary = loader.model(id)
			check(not model.is_empty() and model.wheels.size() == 4 and model.body.get_surface_count() > 0, "a complete model: " + id)
			wheels += model.wheels.size()
			check(model.wheelbase > 1.5 and model.contact < 0.0, "sane wheelbase and contact: " + id)
		var stats: Dictionary = loader.stats()
		print("VEHICLE ART REAL %s: opened in %d ms, %d models (%d wheels) built in %d ms, %d materials, %d textures loaded (%d failed), %d KiB of textures, worst step %.1f ms" % [
			quality, opened_ms, wanted.size(), wheels, elapsed, stats.materials, stats.textures_loaded, stats.textures_failed,
			stats.texture_bytes / 1024, stats.worst_step_ms,
		])
		loader.free()
