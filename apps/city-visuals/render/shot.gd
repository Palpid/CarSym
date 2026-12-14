extends SceneTree
## Loads a city glb (project frame, see apps/city-visuals/city_frame.py) and saves PNGs.
## Needs a renderer: `xvfb-run -a godot --path <dir> --rendering-driver opengl3 --script res://shot.gd`
## Environment: CITY_GLB (path), SHOT_DIR, SHOT_PREFIX, SHOT_VIEWS (comma list of names),
## VIEW_<name> overrides or adds a view as "cam_e,cam_n,cam_u,tgt_e,tgt_n,tgt_u,fov".
## ROAD_LINES (optional JSON from xodr_lines.py: draws the road network in red/yellow).
## A view is a Vector pair given in the project frame (east, north, up) metres.
## Presentation only: it reads no simulation state.

const VIEWS := {
	# name: [camera east, north, up, target east, north, up, fov]
	"street": [-20.0, -140.0, 2.0, 30.0, -60.0, 8.0, 70.0],
	"street2": [60.0, 40.0, 1.8, 30.0, 110.0, 12.0, 70.0],
	"aerial": [-170.0, -260.0, 150.0, 0.0, 0.0, 0.0, 55.0],
	"top": [0.0, 0.0, 560.0, 0.0, 1.0, 0.0, 40.0],
}


func _p(east: float, north: float, up: float) -> Vector3:
	return Vector3(east, up, -north)  # project Z-up to Godot Y-up


func _initialize() -> void:
	await process_frame
	var path := OS.get_environment("CITY_GLB")
	var out := OS.get_environment("SHOT_DIR")
	var prefix := OS.get_environment("SHOT_PREFIX")
	var views := OS.get_environment("SHOT_VIEWS").split(",", false)
	if views.is_empty():
		views = PackedStringArray(["street", "aerial"])
	var started := Time.get_ticks_msec()
	var doc := GLTFDocument.new()
	var state := GLTFState.new()
	var err := doc.append_from_file(path, state)
	if err != OK:
		push_error("cannot read %s: %d" % [path, err])
		quit(1)
		return
	var city: Node = doc.generate_scene(state)
	root.add_child(city)
	print("loaded %s in %d ms" % [path.get_file(), Time.get_ticks_msec() - started])

	var env := Environment.new()
	var sky := Sky.new()
	var sky_material := ProceduralSkyMaterial.new()
	sky_material.sky_top_color = Color(0.32, 0.5, 0.82)
	sky_material.sky_horizon_color = Color(0.72, 0.8, 0.9)
	sky_material.ground_horizon_color = Color(0.72, 0.8, 0.9)
	sky_material.ground_bottom_color = Color(0.35, 0.36, 0.38)
	sky.sky_material = sky_material
	env.background_mode = Environment.BG_SKY
	env.sky = sky
	env.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	env.ambient_light_color = Color(0.74, 0.74, 0.78)
	env.ambient_light_energy = 0.5
	env.reflected_light_source = Environment.REFLECTION_SOURCE_DISABLED
	env.tonemap_mode = Environment.TONE_MAPPER_FILMIC
	env.tonemap_exposure = 0.8
	env.fog_enabled = true
	env.fog_light_color = Color(0.75, 0.82, 0.9)
	env.fog_density = 0.0005
	var world_env := WorldEnvironment.new()
	world_env.environment = env
	root.add_child(world_env)
	var sun := DirectionalLight3D.new()
	sun.light_energy = 0.7
	sun.light_color = Color(1.0, 0.94, 0.84)
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 700.0
	sun.rotation_degrees = Vector3(-48.0, -35.0, 0.0)
	root.add_child(sun)

	# an own plain ground below the city (the glb is only buildings and what OSM2World adds)
	var ground := MeshInstance3D.new()
	var plane := PlaneMesh.new()
	plane.size = Vector2(3000, 3000)
	ground.mesh = plane
	var ground_material := StandardMaterial3D.new()
	ground_material.albedo_color = Color(0.22, 0.22, 0.23)
	ground_material.roughness = 0.95
	ground.material_override = ground_material
	ground.position = Vector3(0, -0.12, 0)
	root.add_child(ground)

	var lines_path := OS.get_environment("ROAD_LINES")
	if not lines_path.is_empty():
		root.add_child(_road_lines(lines_path))

	var camera := Camera3D.new()
	camera.far = 4000.0
	camera.near = 0.2
	root.add_child(camera)
	camera.make_current()
	DirAccess.make_dir_recursive_absolute(out)
	for name in views:
		var v: Array = VIEWS.get(name, [])
		var custom := OS.get_environment("VIEW_" + name)  # "ce,cn,cu,te,tn,tu,fov" in the project frame
		if not custom.is_empty():
			v = []
			for part in custom.split(","):
				v.append(float(part))
		camera.fov = v[6]
		camera.position = _p(v[0], v[1], v[2])
		camera.look_at(_p(v[3], v[4], v[5]), Vector3.UP)
		await process_frame
		await process_frame
		await process_frame
		var image := root.get_viewport().get_texture().get_image()
		var file := "%s/%s%s.png" % [out, prefix, name]
		image.save_png(file)
		print("saved ", file, " ", image.get_size())
	quit(0)


func _road_lines(path: String) -> MeshInstance3D:
	var data = JSON.parse_string(FileAccess.get_file_as_string(path))
	var mesh := ImmediateMesh.new()
	mesh.surface_begin(Mesh.PRIMITIVE_LINES)
	for line in data["edges"]:
		mesh.surface_set_color(Color(1.0, 0.1, 0.1))
		for i in range(line.size() - 1):
			mesh.surface_add_vertex(_p(line[i][0], line[i][1], 0.6))
			mesh.surface_add_vertex(_p(line[i + 1][0], line[i + 1][1], 0.6))
	for line in data["centres"]:
		mesh.surface_set_color(Color(1.0, 0.9, 0.1))
		for i in range(line.size() - 1):
			mesh.surface_add_vertex(_p(line[i][0], line[i][1], 0.7))
			mesh.surface_add_vertex(_p(line[i + 1][0], line[i + 1][1], 0.7))
	mesh.surface_end()
	var material := StandardMaterial3D.new()
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	material.vertex_color_use_as_albedo = true
	material.no_depth_test = false
	var instance := MeshInstance3D.new()
	instance.mesh = mesh
	instance.material_override = material
	instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	return instance
