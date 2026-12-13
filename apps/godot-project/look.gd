extends RefCounted
## Materials, sky and the other purely visual pieces.

## Surface kind of the application contract -> colour.
const SURFACE_COLORS := {
	"driving": Color(0.20, 0.21, 0.23),
	"junction": Color(0.27, 0.28, 0.31),
	"shoulder": Color(0.40, 0.36, 0.30),
	"sidewalk": Color(0.55, 0.54, 0.52),
	"parking": Color(0.22, 0.30, 0.45),
	"biking": Color(0.55, 0.22, 0.18),
	"median": Color(0.25, 0.45, 0.22),
	"other": Color(0.45, 0.35, 0.25),
}
const GRASS := Color(0.27, 0.40, 0.18)


static func add_mesh(parent: Node3D, mesh: Mesh, color: Color, at: Vector3) -> MeshInstance3D:
	var material := StandardMaterial3D.new()
	material.albedo_color = color
	var instance := MeshInstance3D.new()
	instance.mesh = mesh
	instance.material_override = material
	instance.position = at
	parent.add_child(instance)
	return instance


## Speckled, in world coordinates, so that motion shows on a plain surface.
static func _grainy(color: Color, metres: float) -> StandardMaterial3D:
	var noise := FastNoiseLite.new()
	noise.seed = 1
	noise.frequency = 0.05
	var ramp := Gradient.new()
	ramp.set_color(0, Color(0.7, 0.7, 0.7))
	ramp.set_color(1, Color(1.0, 1.0, 1.0))
	var texture := NoiseTexture2D.new()
	texture.width = 256
	texture.height = 256
	texture.seamless = true
	texture.noise = noise
	texture.color_ramp = ramp
	var material := StandardMaterial3D.new()
	material.albedo_color = color
	material.albedo_texture = texture
	material.uv1_triplanar = true
	material.uv1_world_triplanar = true
	material.uv1_scale = Vector3.ONE / metres
	material.roughness = 1.0
	return material


## The road exactly as the bridge gives it: one mesh surface per surface kind.
static func road_mesh(surfaces: Array) -> MeshInstance3D:
	var mesh := ArrayMesh.new()
	for surface: Dictionary in surfaces:
		var arrays := []
		arrays.resize(Mesh.ARRAY_MAX)
		arrays[Mesh.ARRAY_VERTEX] = surface.vertices
		arrays[Mesh.ARRAY_NORMAL] = surface.normals
		mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
		var index := mesh.get_surface_count() - 1
		mesh.surface_set_name(index, surface.kind)
		var color: Color = SURFACE_COLORS.get(surface.kind, SURFACE_COLORS.other)
		mesh.surface_set_material(index, _grainy(color, 6.0))
	var instance := MeshInstance3D.new()
	instance.mesh = mesh
	return instance


## The flat ground of the simulation, which lies under the road.
static func ground(height: float) -> MeshInstance3D:
	var plane := PlaneMesh.new()
	plane.size = Vector2(4000.0, 4000.0)
	var instance := MeshInstance3D.new()
	instance.name = "Ground"
	instance.mesh = plane
	instance.material_override = _grainy(GRASS, 24.0)
	instance.position.y = height
	return instance


static func build_sky(parent: Node3D) -> void:
	var sky_material := ProceduralSkyMaterial.new()
	sky_material.sky_horizon_color = Color(0.75, 0.82, 0.9)
	sky_material.ground_horizon_color = Color(0.75, 0.82, 0.9)
	var sky := Sky.new()
	sky.sky_material = sky_material
	var settings := Environment.new()
	settings.background_mode = Environment.BG_SKY
	settings.sky = sky
	settings.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	settings.ambient_light_color = Color.WHITE
	settings.ambient_light_energy = 0.45
	var environment := WorldEnvironment.new()
	environment.environment = settings
	parent.add_child(environment)

	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-50.0, -30.0, 0.0)
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 120.0
	parent.add_child(sun)


static func hud_label() -> Label:
	var label := Label.new()
	label.position = Vector2(16.0, 12.0)
	label.add_theme_font_size_override("font_size", 22)
	label.add_theme_color_override("font_outline_color", Color.BLACK)
	label.add_theme_constant_override("outline_size", 6)
	return label
