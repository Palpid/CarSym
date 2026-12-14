extends SceneTree
## Headless smoke test of the art loader against a tiny synthetic package built
## here (no CARLA bytes). Run it through ci/godot-smoke.sh, which provides
## SMOKE_PACKAGE (a map package) and a scratch directory in SMOKE_ART_DIR.

const Fixture := preload("res://tests/art_fixture.gd")
const Loader := preload("res://art_loader.gd")
const DT := 1.0 / 60.0

var failed := 0
var _dir := ""


func _initialize() -> void:
	await process_frame
	if not await _run():
		failed += 1
	if failed == 0:
		print("ART SMOKE OK")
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
	_check_reader_errors()
	_check_find_package()
	_check_geometry()
	_check_qualities()
	await _check_in_the_game()
	return true


func _write(name: String, bytes: PackedByteArray) -> String:
	var path := _dir.path_join(name)
	check(Fixture.write(path, bytes), "wrote " + path)
	return path


func _check_reader_errors() -> void:
	var package := ArtPackage.new()
	var missing := package.open(_dir.path_join("nothing.carsymart"))
	check(not missing.ok and not missing.error.is_empty(), "a missing file is an error: %s" % [missing])
	check(not package.is_open(), "and nothing is open")
	var junk := _write("junk.carsymart", "not an archive".to_utf8_buffer())
	check(not package.open(junk).ok, "junk is refused")
	var old := _write("old.carsymart", Fixture.package("x", 2))
	var refused := package.open(old)
	check(not refused.ok and "version 2" in refused.error, "version 2 is refused: %s" % [refused])
	var bytes := Fixture.package("x")
	bytes[3] = bytes[3] ^ 0xff
	check(not package.open(_write("flipped.carsymart", bytes)).ok, "a flipped byte in a header is refused")
	check(package.mesh_surfaces("g0001", false).ok == false, "no mesh from a closed package")
	check(package.groups(0.0, 0.0, -1.0, 0.0).is_empty(), "no groups from a closed package")


func _check_find_package() -> void:
	OS.set_environment(Loader.ENV_PACKAGE, _dir.path_join("absent.carsymart"))
	check(Loader.find_package("town05") == "", "a path that is set but missing means no package")
	var path := _write("synthetic.carsymart", Fixture.package("hill-junction"))
	OS.set_environment(Loader.ENV_PACKAGE, path)
	check(Loader.find_package("town05") == path, "the environment variable wins")
	OS.set_environment(Loader.ENV_PACKAGE, "")
	check(Loader.find_package("no-such-map") == "", "no variable, no package, no error")


func _loader(path: String) -> Node3D:
	var loader: Node3D = Loader.new()
	root.add_child(loader)
	var opened: Dictionary = loader.open(path)
	check(opened.ok, "opens: %s" % [opened])
	return loader


func _groups_of(loader: Node3D) -> Array:
	return loader.find_children("*", "MultiMeshInstance3D", false, false)


## Placements, transforms, mirroring and the ground, at full quality.
func _check_geometry() -> void:
	var path := _write("geometry.carsymart", Fixture.package("hill-junction"))
	var loader := _loader(path)
	check(loader.info().placements == 5 and loader.info().meshes == 1, "the package counts: %s" % [loader.info()])
	check(loader.info().attribution == "CARLA Simulator, CVC/UAB, https://carla.org", "attribution read")
	check(loader.info().redistribution == "pending_verification", "pending verification is reported")
	OS.set_environment(Loader.ENV_RADIUS, "0")
	loader.start("full", Vector2.ZERO, 0.25)
	OS.set_environment(Loader.ENV_RADIUS, "")
	check(loader.build_blocking(20.0), "the build finishes")
	var stats: Dictionary = loader.stats()
	check(stats.instances == 5, "five instances: %s" % [stats])
	var nodes := _groups_of(loader)
	# plain cell 0 (three, one of them turned), mirrored cell 0, overridden cell 3.
	check(nodes.size() == stats.groups and stats.groups == 3, "three groups: %d" % nodes.size())
	check(stats.meshes == 3, "a mesh per winding and override: %s" % [stats])

	# The headless renderer keeps no instance data, so what the loader handed over is read.
	var turned := Vector3.ZERO
	var mirrored_count := 0
	var origins := []
	for built: Dictionary in loader.built_groups():
		var buffer: PackedFloat32Array = built.transforms
		check(buffer.size() == 12 * built.count, "12 floats per instance")
		for i in built.count:
			var transform := Transform3D(
				Basis(
					Vector3(buffer[12 * i], buffer[12 * i + 4], buffer[12 * i + 8]),
					Vector3(buffer[12 * i + 1], buffer[12 * i + 5], buffer[12 * i + 9]),
					Vector3(buffer[12 * i + 2], buffer[12 * i + 6], buffer[12 * i + 10])
				),
				Vector3(buffer[12 * i + 3], buffer[12 * i + 7], buffer[12 * i + 11])
			)
			origins.append(transform.origin)
			check(built.mirrored == (transform.basis.determinant() < 0.0), "mirrored groups are the negative determinants")
			if built.mirrored:
				mirrored_count += 1
				check(transform.origin.is_equal_approx(Vector3(14.0, 0.0, 0.0)), "the mirror stands at x = 14: %s" % transform.origin)
			if transform.origin.is_equal_approx(Vector3(11.0, 0.0, -2.0)):
				# The project point (1, 0, 0) is the Godot point (1, 0, 0).
				turned = transform * Vector3(1.0, 0.0, 0.0)
	check(origins.size() == 5, "five instances in the buffers")
	check(turned.is_equal_approx(Vector3(11.0, 0.0, -4.0)), "position + R(scale * p), in Godot's frame: %s" % turned)
	check(mirrored_count == 1, "one mirrored instance")
	var plain: Dictionary = loader.package.mesh_surfaces("g0001", false)
	var kept: Dictionary = loader.package.mesh_surfaces("g0001", true)
	check(plain.ok and kept.ok and plain.surfaces.size() == 2, "both variants read, one surface per slot")
	var a: PackedInt32Array = plain.surfaces[0].indices
	var b: PackedInt32Array = kept.surfaces[0].indices
	check(a.size() == 6 and a[1] == b[2] and a[2] == b[1] and a[0] == b[0], "the winding of the mirrored variant is turned around: %s vs %s" % [a, b])
	check(plain.surfaces[0].tangents.size() == 4 * plain.surfaces[0].vertices.size(), "tangents for every vertex")
	check(plain.slots == PackedStringArray(["m0001", ""]), "the slot table: %s" % [plain.slots])

	var ground: MeshInstance3D = loader.get_node_or_null("ArtGround")
	check(ground != null and is_equal_approx(ground.position.y, 0.25), "an own ground at the ground height")
	var stage := Node3D.new()
	var simulated := MeshInstance3D.new()
	simulated.name = "Ground"
	stage.add_child(simulated)
	loader.cover_ground(stage)
	check(not simulated.visible, "the ground of the simulation is covered")
	check(loader.find_children("*", "CollisionObject3D", true, false).is_empty(), "no collision from art")
	loader.free()
	stage.free()


## What each quality reads, shrinks and skips.
func _check_qualities() -> void:
	var path := _write("quality.carsymart", Fixture.package("hill-junction"))
	OS.set_environment(Loader.ENV_RADIUS, "0")

	var low := _loader(path)
	low.start("low", Vector2.ZERO, 0.0)
	check(low.build_blocking(20.0), "low finishes")
	var stats: Dictionary = low.stats()
	check(stats.textures_requested == 1 and stats.textures_loaded == 1, "low reads the base colour only: %s" % [stats])
	var material: BaseMaterial3D = low._material("m0001")
	check(material is StandardMaterial3D and not (material is ORMMaterial3D), "low: a plain material")
	check(material.albedo_texture != null and material.albedo_texture.get_width() == 256, "512 px shrunk to the 256 px of low")
	check(material.albedo_texture.get_image().is_compressed(), "and block-compressed")
	check(material.albedo_texture.get_image().has_mipmaps(), "with mipmaps")
	check(not material.normal_enabled, "no normal map at low")
	var grey: BaseMaterial3D = low._material("")
	check(grey.albedo_color.is_equal_approx(Loader.GREY), "a null slot is neutral grey")
	var masked: BaseMaterial3D = low._material("m0002")
	check(
		masked.transparency == BaseMaterial3D.TRANSPARENCY_ALPHA_SCISSOR
		and masked.cull_mode == BaseMaterial3D.CULL_DISABLED
		and is_equal_approx(masked.roughness, 0.4),
		"masked, two-sided, with its factors"
	)
	low.free()

	var full := _loader(path)
	# Uncompressed, so that the pixels can be read back.
	full.start("full", Vector2.ZERO, 0.0, {"compress": false})
	check(full.build_blocking(20.0), "full finishes")
	stats = full.stats()
	check(stats.textures_requested == 3 and stats.textures_loaded == 3, "full reads base colour, normal and ORM: %s" % [stats])
	material = full._material("m0001")
	check(material is ORMMaterial3D, "full: the packed ORM material")
	check(material.get_texture(BaseMaterial3D.TEXTURE_ORM) != null, "with its ORM texture")
	check(material.albedo_texture.get_width() == 512, "512 px kept at full")
	check(material.normal_enabled and material.normal_texture != null, "and its normal map")
	var pixel := material.normal_texture.get_image().get_pixel(0, 0)
	# The fixture's PNG is (0.5, 0.25, 1.0); the loader swaps red and blue back (the CARLA PNGs are
	# BGR, docs/CITY_VISUALS.md "Channel order"), and the tangents do the green flip.
	check(absf(pixel.g - 0.25) < 0.01 and absf(pixel.r - 1.0) < 0.01 and absf(pixel.b - 0.5) < 0.01, "the normal map has red and blue swapped, green untouched: %s" % pixel)
	check(stats.texture_bytes > 0, "texture bytes are counted")
	full.free()

	# With the swap off (a package that was written right) the pixels are as stored.
	Loader.swap_red_blue = false
	var plain := _loader(path)
	plain.start("full", Vector2.ZERO, 0.0, {"compress": false})
	check(plain.build_blocking(20.0), "the unswapped load finishes")
	var kept: Color = plain._material("m0001").normal_texture.get_image().get_pixel(0, 0)
	check(absf(kept.r - 0.5) < 0.01 and absf(kept.b - 1.0) < 0.01, "CARSYM_ART_SWAP_RB=0: the normal map is as stored: %s" % kept)
	plain.free()
	Loader.swap_red_blue = true

	# A budget of nothing: every texture is skipped, the flat colours stay.
	var starved := _loader(path)
	starved.start("low", Vector2.ZERO, 0.0, {"budget_mib": 0})
	check(starved.build_blocking(20.0), "an empty budget still finishes")
	check(starved.stats().textures_skipped == 1 and starved.stats().textures_loaded == 0, "the texture was skipped")
	check(starved._material("m0001").albedo_texture == null, "the material keeps its flat colour")
	starved.free()
	OS.set_environment(Loader.ENV_RADIUS, "")

	# A radius: only what is near the centre.
	var near := _loader(path)
	near.start("low", Vector2(10.0, 0.0), 0.0)
	check(near.build_blocking(20.0), "radius finishes")
	check(near.stats().instances == 4, "the far instance is left out: %s" % [near.stats()])
	near.free()
	var nothing := _loader(path)
	nothing.start("low", Vector2(-9000.0, 0.0), 0.0)
	check(nothing.build_blocking(20.0) and nothing.stats().instances == 0, "nothing near, nothing built")
	nothing.free()


## Menu and game: hidden without a package, one line of credit with it, the
## wrong map is a note and not a failure, and the simulation has no art in it.
func _check_in_the_game() -> void:
	var package := OS.get_environment("SMOKE_PACKAGE")
	check(not package.is_empty(), "SMOKE_PACKAGE is set")
	OS.set_environment(Loader.ENV_PACKAGE, _dir.path_join("absent.carsymart"))
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.set_process(false)
	await process_frame
	check(not main.menu.art_visible() and main.menu.art_quality() == "off", "without a package the menu has no art option")
	check(main.start_drive("carsym-circuit", main.menu.vehicle_id(), main.menu.spawn_point()), "drives as ever")
	check(main.art() == null and not main.hud_text().contains("Arte"), "and nothing of the art is shown")
	main.open_menu()

	check(main.install_map(package), "installs a map")
	var path := _write("game.carsymart", Fixture.package("hill-junction"))
	OS.set_environment(Loader.ENV_PACKAGE, path)
	OS.set_environment(Loader.ENV_RADIUS, "0")
	main.open_menu()
	check(main.menu.art_visible(), "with a package the option appears")
	check(main.menu.art_quality() == "off", "and starts off")
	check(main.menu.map_id() == "hill-junction", "on the installed map")
	main.menu.art_option.select(1)
	check(main.menu.art_quality() == "low", "low chosen")
	main.menu.drive_button.pressed.emit()
	check(main.art() != null and main.art().quality == "low", "the art loads with the drive")
	check(main.is_loading() and main.loading_screen().visible, "behind the loading screen")
	check(main.art().build_blocking(20.0), "and finishes")
	check(main.art().is_ready(), "ready as well")
	main.set_process(true)
	await process_frame
	await process_frame
	main.set_process(false)
	check(not main.is_loading() and not main.loading_screen().visible, "the screen goes away once the art is ready")
	check(main.art().stats().instances == 5, "five instances placed")
	main.drive(DT, 1.0, 0.0, 0.0)
	var text: String = main.hud_text()
	check(not ("CARLA" in text or "CVC" in text or "pendiente" in text or "Arte" in text), "no credits or notices in the HUD: " + text)
	check(text.split("\n").size() == 1, "a drive HUD of one line: " + text)
	check(main.find_children("*", "CollisionObject3D", true, false).is_empty(), "the art adds no collision")
	var road_material: BaseMaterial3D = main.road().mesh.surface_get_material(0)
	check(road_material.grow and road_material.grow_amount < 0.0, "the road is drawn a little lower, against flicker")
	main.reset()
	check(main.art() != null, "a reset keeps the art")
	check(main.find_children("Ground", "MeshInstance3D", true, false).all(func(n: Node) -> bool: return not n.visible), "the ground of the simulation is covered")
	main.open_menu()
	check(main.art() == null, "the menu frees it")

	# The package is for another map than the one chosen: a note, and the drive goes on.
	check(main.start_drive("carsym-circuit", main.menu.vehicle_id(), main.menu.spawn_point()) or true, "")
	main.open_menu()
	main.menu.map_option.select(0)
	main.menu.map_option.item_selected.emit(0)
	check(main.menu.map_id() == "carsym-circuit" and main.menu.art_visible(), "the option is offered for any map the file may serve")
	main.menu.art_option.select(2)
	check(main.start_drive("carsym-circuit", main.menu.vehicle_id(), main.menu.spawn_point()), "the drive starts")
	check(main.art() == null, "no art for a package of another map")
	main.drive(DT, 0.0, 0.0, 0.0)
	check("otro mapa" in main.art_note() and not ("otro mapa" in main.hud_text()), "the note is for the log, not the HUD: " + main.hud_text())
	OS.set_environment(Loader.ENV_PACKAGE, "")
	OS.set_environment(Loader.ENV_RADIUS, "")
	main.free()
