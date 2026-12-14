extends RefCounted
## Tiny synthetic inputs for the city tests, built here so that no OSM, CARLA or
## OSM2World byte is ever stored in the repository: a glb of boxes and a `.carsymmap`
## (a ustar archive) whose OpenDRIVE header names a frame origin.

const ORIGIN := Vector2(41.39199, 2.16597)


## A box as {name, kind (packed pieces only), material, tint (Color), centre (Vector3
## in the project frame: X east, Y north, Z up), size (Vector3)}.
static func box(name: String, material: String, centre: Vector3, size: Vector3, tint := Color(0.8, 0.7, 0.6), kind := "") -> Dictionary:
	return {"name": name, "material": material, "centre": centre, "size": size, "tint": tint, "kind": kind}


## Boxes that look like what `city_pack.py` writes: pieces named "<kind> <x>,<y>", all
## with vertex colours, the scene extras say `packed`.
static func packed(origin: Vector2 = ORIGIN, preset := "cc0") -> PackedByteArray:
	return glb([
		box("buildings 0,0", "FACADE_STUCCO_A", Vector3(20.0, 30.0, 10.0), Vector3(10.0, 10.0, 20.0), Color.WHITE),
		box("buildings 1,0", "ROOF_FLAT_CONCRETE", Vector3(150.0, 30.0, 10.0), Vector3(10.0, 10.0, 20.0), Color.WHITE),
		box("props 0,0", "TextureAtlas", Vector3(5.0, 8.0, 3.0), Vector3(1.0, 1.0, 6.0), Color.WHITE),
		box("ground 0,0", "PAVING_STONE", Vector3(0.0, 12.0, 0.0), Vector3(8.0, 8.0, 0.02), Color.WHITE),
	], origin, {"preset": preset, "packed": true})


## What `city_frame.py` writes before packing: one node per object, OSM2World's roads
## among them (a `Road` node, and unnamed asphalt and markings), tints in the factor.
static func unpacked(origin: Vector2 = ORIGIN) -> PackedByteArray:
	return glb([
		box("", "FACADE_STUCCO_A", Vector3(20.0, 30.0, 10.0), Vector3(10.0, 10.0, 20.0)),
		box("Road Carrer de Prova", "ASPHALT", Vector3(0.0, 0.0, 0.0), Vector3(60.0, 8.0, 0.02)),
		box("", "ASPHALT", Vector3(0.0, 10.0, 0.0), Vector3(60.0, 4.0, 0.02)),
		box("", "road_marking_dash", Vector3(0.0, 0.0, 0.03), Vector3(4.0, 0.2, 0.01)),
		box("Tree n1", "TextureAtlas", Vector3(5.0, 8.0, 3.0), Vector3(1.0, 1.0, 6.0)),
	], origin, {})


## A glb 2.0 of `boxes` (see `box`) in the project frame under a root node that rotates Z-up to
## Y-up, with `scenes[0].extras.carsym_frame` naming `origin`. `city` is `carsym_city`, or empty.
static func glb(boxes: Array, origin: Vector2, city: Dictionary, frame_key := "carsym_frame") -> PackedByteArray:
	var binary := StreamPeerBuffer.new()
	var views: Array = []
	var accessors: Array = []
	var materials: Array = []
	var material_ids := {}
	var meshes: Array = []
	var nodes: Array = [{"name": "carsym-city", "rotation": [-0.7071067811865476, 0.0, 0.0, 0.7071067811865476], "children": []}]
	for entry: Dictionary in boxes:
		var data := _box_arrays(entry.centre, entry.size, entry.tint)
		var attributes := {}
		for key: String in ["POSITION", "NORMAL", "COLOR_0"]:
			attributes[key] = accessors.size()
			var width: int = 4 if key == "COLOR_0" else 3
			views.append({"buffer": 0, "byteOffset": binary.get_position(), "byteLength": data[key].size() * 4})
			for value: float in data[key]:
				binary.put_float(value)
			var accessor := {
				"bufferView": views.size() - 1, "componentType": 5126, "count": data[key].size() / width,
				"type": "VEC4" if key == "COLOR_0" else "VEC3",
			}
			if key == "POSITION":
				accessor["min"] = _bound(data[key], true)
				accessor["max"] = _bound(data[key], false)
			accessors.append(accessor)
		views.append({"buffer": 0, "byteOffset": binary.get_position(), "byteLength": data.indices.size() * 4})
		for index: int in data.indices:
			binary.put_u32(index)
		accessors.append({"bufferView": views.size() - 1, "componentType": 5125, "count": data.indices.size(), "type": "SCALAR"})
		if not material_ids.has(entry.material):
			material_ids[entry.material] = materials.size()
			var factor: Color = entry.tint
			materials.append({
				"name": entry.material, "doubleSided": false,
				"pbrMetallicRoughness": {"baseColorFactor": [factor.r, factor.g, factor.b, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0},
			})
		meshes.append({"primitives": [{
			"attributes": attributes, "indices": accessors.size() - 1, "material": material_ids[entry.material],
		}]})
		var node := {"mesh": meshes.size() - 1}
		if entry.name != "":
			node["name"] = entry.name
		nodes.append(node)
		nodes[0].children.append(nodes.size() - 1)
	var extras := {frame_key: {
		"vertex_frame": "metres, X east, Y north, Z up", "projection_origin_lat_lon": [origin.x, origin.y],
	}}
	if not city.is_empty():
		extras["carsym_city"] = city
	var document := {
		"asset": {"version": "2.0", "generator": "city_fixture.gd"},
		"scene": 0, "scenes": [{"nodes": [0], "extras": extras}], "nodes": nodes, "meshes": meshes,
		"materials": materials, "accessors": accessors, "bufferViews": views,
		"buffers": [{"byteLength": binary.get_position()}],
	}
	var text := JSON.stringify(document).to_utf8_buffer()
	while text.size() % 4 != 0:
		text.append(0x20)
	var bin := binary.data_array
	while bin.size() % 4 != 0:
		bin.append(0)
	var out := StreamPeerBuffer.new()
	out.put_data("glTF".to_ascii_buffer())
	out.put_u32(2)
	out.put_u32(12 + 8 + text.size() + 8 + bin.size())
	out.put_u32(text.size())
	out.put_data("JSON".to_ascii_buffer())
	out.put_data(text)
	out.put_u32(bin.size())
	out.put_data(PackedByteArray([0x42, 0x49, 0x4E, 0x00]))
	out.put_data(bin)
	return out.data_array


static func _bound(values: Array, lowest: bool) -> Array:
	var found := [INF, INF, INF] if lowest else [-INF, -INF, -INF]
	for i in values.size():
		var axis := i % 3
		found[axis] = minf(found[axis], values[i]) if lowest else maxf(found[axis], values[i])
	return found


static func _box_arrays(centre: Vector3, size: Vector3, tint: Color) -> Dictionary:
	var positions: Array = []
	var normals: Array = []
	var colours: Array = []
	var indices: Array = []
	var faces := [
		[Vector3(1, 0, 0), Vector3(0, 1, 0), Vector3(0, 0, 1)],
		[Vector3(-1, 0, 0), Vector3(0, 0, 1), Vector3(0, 1, 0)],
		[Vector3(0, 1, 0), Vector3(0, 0, 1), Vector3(1, 0, 0)],
		[Vector3(0, -1, 0), Vector3(1, 0, 0), Vector3(0, 0, 1)],
		[Vector3(0, 0, 1), Vector3(1, 0, 0), Vector3(0, 1, 0)],
		[Vector3(0, 0, -1), Vector3(0, 1, 0), Vector3(1, 0, 0)],
	]
	for face: Array in faces:
		var normal: Vector3 = face[0]
		var u: Vector3 = face[1]
		var v: Vector3 = face[2]
		var base := positions.size() / 3
		for corner in [Vector2(-1, -1), Vector2(1, -1), Vector2(1, 1), Vector2(-1, 1)]:
			var point: Vector3 = centre + (normal + u * corner.x + v * corner.y) * size * 0.5
			positions.append_array([point.x, point.y, point.z])
			normals.append_array([normal.x, normal.y, normal.z])
			colours.append_array([tint.r, tint.g, tint.b, 1.0])
		indices.append_array([base, base + 1, base + 2, base, base + 2, base + 3])
	return {"POSITION": positions, "NORMAL": normals, "COLOR_0": colours, "indices": indices}


## A `.carsymmap` (ustar) made from the package `base` (the hill of the smoke tests, which
## `simctl map pack` wrote): same manifest with the id `id`, same OpenDRIVE with a header that has
## `origin` as its geoReference (none when `origin` is Vector2.INF).
static func map_package(id: String, origin: Vector2, base := "") -> PackedByteArray:
	if base.is_empty():
		base = OS.get_environment("SMOKE_PACKAGE")
	var files := _read_tar(base)
	var header := "<header revMajor=\"1\" revMinor=\"6\"/>"
	if origin != Vector2.INF:
		header = (
			"<header revMajor=\"1\" revMinor=\"6\"><geoReference><![CDATA[+proj=aeqd +lat_0=%s +lon_0=%s +x_0=0 +y_0=0 +datum=WGS84 +units=m +no_defs]]></geoReference></header>"
			% [str(origin.x), str(origin.y)]
		)
	var xodr: String = files["map.xodr"].get_string_from_utf8().replace("<header revMajor=\"1\" revMinor=\"6\"/>", header)
	# The manifest lists the size and the SHA-256 of the OpenDRIVE: swap them as text (a parse would turn 1 into 1.0).
	var old_xodr: PackedByteArray = files["map.xodr"]
	var manifest: String = files["manifest.json"].get_string_from_utf8()
	manifest = manifest.replace("\"id\": \"hill-junction\"", "\"id\": \"%s\"" % id)
	manifest = manifest.replace("\"bytes\": %d" % old_xodr.size(), "\"bytes\": %d" % xodr.to_utf8_buffer().size())
	manifest = manifest.replace(_sha256(old_xodr), _sha256(xodr.to_utf8_buffer()))
	var out := PackedByteArray()
	for entry: Array in [["manifest.json", manifest.to_utf8_buffer()], ["map.xodr", xodr.to_utf8_buffer()], ["LICENSES", files["LICENSES"]]]:
		out.append_array(_tar_entry(entry[0], entry[1]))
	out.resize(out.size() + 1024)
	return out


static func _sha256(bytes: PackedByteArray) -> String:
	var context := HashingContext.new()
	context.start(HashingContext.HASH_SHA256)
	context.update(bytes)
	return context.finish().hex_encode()


## The files of a ustar archive: {name: bytes}.
static func _read_tar(path: String) -> Dictionary:
	var bytes := FileAccess.get_file_as_bytes(path)
	var files := {}
	var offset := 0
	while offset + 512 <= bytes.size() and bytes[offset] != 0:
		var name := bytes.slice(offset, offset + 100).get_string_from_utf8()
		var size := 0
		for byte in bytes.slice(offset + 124, offset + 135):
			if byte >= 48 and byte <= 55:
				size = size * 8 + byte - 48
		files[name] = bytes.slice(offset + 512, offset + 512 + size)
		offset += 512 + ((size + 511) / 512) * 512
	return files


static func _tar_entry(name: String, body: PackedByteArray) -> PackedByteArray:
	var header := PackedByteArray()
	header.resize(512)
	var put := func(offset: int, text: String) -> void:
		var bytes := text.to_ascii_buffer()
		for i in bytes.size():
			header[offset + i] = bytes[i]
	put.call(0, name)
	# The block is zero-filled, so every field ends in a NUL by itself.
	put.call(100, "0000644")
	put.call(108, "0000000")
	put.call(116, "0000000")
	put.call(124, "%011o" % body.size())
	put.call(136, "00000000000")
	for i in 8:
		header[148 + i] = 0x20
	header[156] = 0x30
	put.call(257, "ustar")
	put.call(263, "00")
	var sum := 0
	for byte in header:
		sum += byte
	put.call(148, "%06o" % sum)
	header[155] = 0x20
	var out := header.duplicate()
	out.append_array(body)
	var pad := (512 - body.size() % 512) % 512
	out.resize(out.size() + pad)
	return out


static func write(path: String, bytes: PackedByteArray) -> bool:
	DirAccess.make_dir_recursive_absolute(path.get_base_dir())
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		return false
	file.store_buffer(bytes)
	file.close()
	return true
