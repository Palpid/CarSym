extends RefCounted
## Builds a tiny synthetic art package (format version 3) for the tests, with
## no CARLA bytes: a tetrahedron, three textures and a few placements.

const SQRT_HALF := 0.70710678


static func _put(header: PackedByteArray, offset: int, text: String) -> void:
	for i in text.length():
		header[offset + i] = text.unicode_at(i)


## A ustar archive of [name, bytes] entries, as docs/ART_PACKAGE.md describes.
static func tar(entries: Array) -> PackedByteArray:
	var out := PackedByteArray()
	for entry: Array in entries:
		var data: PackedByteArray = entry[1]
		var header := PackedByteArray()
		header.resize(512)
		_put(header, 0, entry[0])
		_put(header, 100, "0000644")
		_put(header, 124, "%011o" % data.size())
		header[156] = 48
		_put(header, 257, "ustar")
		_put(header, 263, "00")
		var sum := 0
		for i in 512:
			sum += 32 if i >= 148 and i < 156 else header[i]
		_put(header, 148, "%06o" % sum)
		header[155] = 32
		out.append_array(header)
		out.append_array(data)
		var padding := (512 - data.size() % 512) % 512
		var zeros := PackedByteArray()
		zeros.resize(padding)
		out.append_array(zeros)
	var end := PackedByteArray()
	end.resize(1024)
	out.append_array(end)
	return out


## A tetrahedron with counter-clockwise outward faces and two material slots.
static func tetra() -> PackedByteArray:
	var positions := [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]]
	var indices := [0, 2, 1, 0, 3, 2, 0, 1, 3, 1, 2, 3]
	var b := StreamPeerBuffer.new()
	b.put_data("CSM1".to_ascii_buffer())
	b.put_u32(4)
	b.put_u32(12)
	b.put_u8(2)
	b.put_u8(3)
	b.put_u16(2)
	for v in [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]:
		b.put_float(v)
	for range_: Array in [[0, 0, 6], [1, 6, 6]]:
		for v: int in range_:
			b.put_u32(v)
	for p: Array in positions:
		for c: int in p:
			b.put_float(c)
	for p: Array in positions:
		b.put_float(p[0])
		b.put_float(p[1])
	for p in positions:
		b.put_16(0)
		b.put_16(0)
		b.put_16(32767)
	while b.get_size() % 4 != 0:
		b.put_u8(0)
	for i: int in indices:
		b.put_u16(i)
	return b.data_array


static func png(side: int, color: Color) -> PackedByteArray:
	var image := Image.create_empty(side, side, false, Image.FORMAT_RGBA8)
	image.fill(color)
	return image.save_png_to_buffer()


static func _json(value: Variant) -> PackedByteArray:
	return JSON.stringify(value).to_utf8_buffer()


static func _placement(mesh: String, at: Array, rotation: Array, scale: Array, materials: Variant = null) -> Dictionary:
	var placement := {
		"mesh": mesh, "level": "l01", "kind": "static_actor",
		"position": at, "rotation": rotation, "scale": scale,
	}
	if materials != null:
		placement["materials"] = materials
	return placement


## The archive of a package for `map`. `version` is the format version written.
static func package(map: String, version: int = 3) -> PackedByteArray:
	var materials := {
		"schema_version": version,
		"materials": [
			{
				"id": "m0001", "blend_mode": "opaque", "two_sided": false,
				"base_color_factor": [1.0, 1.0, 1.0, 1.0], "roughness": null, "metallic": null,
				"textures": {"base_color": "t0001", "normal": "t0002", "orm": "t0003"},
			},
			{
				"id": "m0002", "blend_mode": "masked", "two_sided": true,
				"base_color_factor": [0.8, 0.2, 0.2, 1.0], "roughness": 0.4, "metallic": 0.0,
				"textures": {},
			},
		],
		"textures": [
			{"id": "t0001", "file": "textures/t0001.png", "width": 512, "height": 512, "bytes": 0, "sha256": ""},
			{"id": "t0002", "file": "textures/t0002.png", "width": 16, "height": 16, "bytes": 0, "sha256": ""},
			{"id": "t0003", "file": "textures/t0003.png", "width": 8, "height": 8, "bytes": 0, "sha256": ""},
		],
	}
	var meshes := {
		"schema_version": version,
		"meshes": [
			{
				"id": "g0001", "file": "meshes/g0001.msh", "vertices": 4, "triangles": 4, "bytes": 0,
				"sha256": "", "bbox_min": [0, 0, 0], "bbox_max": [1, 1, 1], "slots": ["m0001", null],
			},
		],
	}
	var identity := [0.0, 0.0, 0.0, 1.0]
	var placements := {
		"schema_version": version,
		"frame": "project frame",
		"levels": [{"id": "l01", "placements": 5}],
		"placements": [
			_placement("g0001", [10.0, 0.0, 0.0], identity, [1.0, 1.0, 1.0]),
			_placement("g0001", [12.0, 0.0, 0.0], identity, [1.0, 1.0, 1.0]),
			# Turned +90 degrees about Z and doubled: the point (1, 0, 0) of the mesh
			# goes to (11, 4, 0) of the project frame.
			_placement("g0001", [11.0, 2.0, 0.0], [0.0, 0.0, SQRT_HALF, SQRT_HALF], [2.0, 2.0, 2.0]),
			# Mirrored.
			_placement("g0001", [14.0, 0.0, 0.0], identity, [-1.0, 1.0, 1.0]),
			# Far away, with the second slot overridden.
			_placement("g0001", [500.0, 0.0, 0.0], identity, [1.0, 1.0, 1.0], [null, "m0002"]),
		],
	}
	var files := [
		["LICENSES", "Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n".to_utf8_buffer()],
		["materials.json", _json(materials)],
		["meshes.json", _json(meshes)],
		["meshes/g0001.msh", tetra()],
		["placements.json", _json(placements)],
		["textures/t0001.png", png(512, Color(0.9, 0.2, 0.2))],
		["textures/t0002.png", png(16, Color(0.5, 0.25, 1.0))],
		["textures/t0003.png", png(8, Color(1.0, 0.5, 0.0))],
	]
	var records := []
	for file: Array in files:
		var data: PackedByteArray = file[1]
		records.append({"path": file[0], "bytes": data.size(), "sha256": _sha256(data)})
	var manifest := {
		"schema_version": version, "format": "carsymart", "stage": "textures_materials_meshes_placements",
		"map": map, "licence": "CC-BY-4.0 (synthetic)", "redistribution": "pending_verification",
		"ships_in_distribution": false, "files": records,
	}
	files.append(["MANIFEST.json", _json(manifest)])
	return tar(files)


static func _sha256(data: PackedByteArray) -> String:
	var context := HashingContext.new()
	context.start(HashingContext.HASH_SHA256)
	context.update(data)
	return context.finish().hex_encode()


static func write(path: String, bytes: PackedByteArray) -> bool:
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		return false
	file.store_buffer(bytes)
	file.close()
	return true
