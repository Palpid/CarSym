#!/usr/bin/env python3
"""Packs a city glb (city_frame.py output) for the game: fewer meshes, fewer materials.

    city_pack.py in.glb out.glb --preset cc0 [--cell 128] [--no-sidewalks]

What the Godot node (apps/godot-project/city_visuals.gd) needs and OSM2World does not give:

* The OSM2World roads, junctions, markings, arrows, kerbs and cobbles are dropped (the simulation road is the
  drivable surface and they overlap it). Sidewalk and plaza paving (`Road*` nodes with paving materials) stay as
  a `ground` kind unless `--no-sidewalks`; the other kinds are `buildings`, `props` (trees, lamps, fences, hedges)
  and `water`.
* The colour of a material (`baseColorFactor`) is moved into the vertex colours (`COLOR_0` times the factor, which
  is what glTF defines), so that the roughly 1 000 materials, one per tint, become the few that differ in texture.
  Godot's renderer reads vertex colours as sRGB (measured: a linear 0.533 came out as 0.25 on screen, and the
  `vertex_color_is_srgb` flag changed nothing in the compatibility renderer), so the packed `COLOR_0` holds the
  sRGB encoding of the linear tint and the scene extras say so (`vertex_colour_encoding`); other viewers will show
  the tints a little lighter.
* Everything is merged per (cell, kind): one mesh per square of `--cell` metres and kind, one primitive per
  material. 4 364 nodes and 924 materials become a few dozen meshes and a few dozen materials.
* The scene extras keep `carsym_frame` and gain `carsym_city` (preset, cell size, counts, the cell of each node).

Deterministic: sorted cells, materials numbered by first use, no clocks, no randomness. The vertex data stays
Z-up in the project frame and the root node keeps the rotation to Y-up, as city_frame.py wrote them.
"""

import argparse
import json
import re
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from glbio import BufferBuilder, accessor_array, image_bytes, read_glb, write_glb  # noqa: E402

# Materials that belong to roads (drawn by the simulation instead); matched on the glTF material name.
ROAD_MATERIALS = re.compile(r"^(ASPHALT|Asphalt|ROAD_MARKING|road_|SETT)")
PAVING_MATERIALS = re.compile(r"^(PAVING_STONE|PavingStones)")
WATER_MATERIALS = re.compile(r"^WATER")
PROP_NODES = re.compile(r"^(Tree|StreetLamp|HandRail|PoleFence|Wall|Fence|Bench|Hedge)")
KINDS = ("buildings", "props", "ground", "water")


def srgb_encode(linear):
    """The sRGB transfer curve (IEC 61966-2-1) of linear values in 0..1."""
    return np.where(linear <= 0.0031308, linear * 12.92, 1.055 * np.power(np.maximum(linear, 0.0), 1.0 / 2.4) - 0.055)


def classify(name, material_name, sidewalks=True):
    """The kind of one node (a name and the name of its material), or None to drop it."""
    if name.startswith("Road"):
        # Roads, junctions and crossings go; only their paving survives as sidewalk.
        if sidewalks and PAVING_MATERIALS.match(material_name):
            return "ground"
        return None
    if ROAD_MATERIALS.match(material_name):
        return None
    if PAVING_MATERIALS.match(material_name) or material_name.startswith("GRASS"):
        return "ground"
    if WATER_MATERIALS.match(material_name):
        return "water"
    if PROP_NODES.match(name) or material_name.startswith(("TextureAtlas", "STEEL", "WOOD", "STONE")):
        return "props"
    return "buildings"


def material_key(material):
    """Identity of a material once its tint is moved to the vertices (the name is not part of it)."""
    entry = json.loads(json.dumps(material))
    entry.pop("name", None)
    pbr = entry.setdefault("pbrMetallicRoughness", {})
    factor = pbr.get("baseColorFactor", [1.0, 1.0, 1.0, 1.0])
    pbr["baseColorFactor"] = [1.0, 1.0, 1.0, round(float(factor[3]), 4)]
    return json.dumps(entry, sort_keys=True), factor


def pack(source, destination, preset, cell=128.0, sidewalks=True):
    document, binary = read_glb(source)
    frame = document["scenes"][document.get("scene", 0)]["extras"]["carsym_frame"]
    names = [m.get("name", "") for m in document["materials"]]

    # 1. classify, bake the tint and bucket every primitive by (cell, kind, material identity)
    buckets = {}
    material_by_key = {}
    dropped = {}
    kept = {kind: 0 for kind in KINDS}
    for node in document["nodes"]:
        if "mesh" not in node:
            continue
        for primitive in document["meshes"][node["mesh"]]["primitives"]:
            material_name = names[primitive["material"]] if "material" in primitive else ""
            kind = classify(node.get("name", ""), material_name, sidewalks)
            if kind is None:
                dropped[material_name or node.get("name", "?")] = dropped.get(material_name or node.get("name", "?"), 0) + 1
                continue
            key, factor = material_key(document["materials"][primitive["material"]])
            material_by_key.setdefault(key, primitive["material"])
            attrs = primitive["attributes"]
            position = accessor_array(document, binary, attrs["POSITION"]).astype(np.float32)
            normal = accessor_array(document, binary, attrs["NORMAL"]).astype(np.float32)
            uv = accessor_array(document, binary, attrs["TEXCOORD_0"]).astype(np.float32) if "TEXCOORD_0" in attrs else None
            colour = np.ones((len(position), 4), np.float32)
            if "COLOR_0" in attrs:
                given = accessor_array(document, binary, attrs["COLOR_0"]).astype(np.float32)
                colour[:, : given.shape[1]] = given
            colour[:, :3] = srgb_encode(colour[:, :3] * np.asarray(factor[:3], np.float32)).astype(np.float32)
            index = accessor_array(document, binary, primitive["indices"]).astype(np.uint32) if "indices" in primitive \
                else np.arange(len(position), dtype=np.uint32)
            centre = (position.min(axis=0) + position.max(axis=0)) / 2.0
            cell_id = (int(np.floor(centre[0] / cell)), int(np.floor(centre[1] / cell)))
            buckets.setdefault((cell_id, kind), {}).setdefault(key, []).append((position, normal, uv, colour, index))
            kept[kind] += 1

    # 2. emit: images, textures and materials numbered by first use, one mesh per (cell, kind)
    out = {"asset": {"version": "2.0", "generator": "carsym city_pack.py over " + document["asset"].get("generator", "?")}}
    builder = BufferBuilder(out)
    out["materials"], out["textures"], out["samplers"], out["images"] = [], [], [], []
    tables = {"material": {}, "texture": {}, "sampler": {}, "image": {}}

    def remap(table, target, old, build):
        if old not in tables[table]:
            tables[table][old] = len(target)
            target.append(build(old))
        return tables[table][old]

    def image(old):
        entry = {k: v for k, v in document["images"][old].items() if k != "bufferView"}
        entry["bufferView"] = builder.image(image_bytes(document, binary, old))
        return entry

    def texture(old):
        entry = dict(document["textures"][old])
        if "sampler" in entry:
            entry["sampler"] = remap("sampler", out["samplers"], entry["sampler"], lambda i: dict(document["samplers"][i]))
        if "source" in entry:
            entry["source"] = remap("image", out["images"], entry["source"], image)
        return entry

    def material(old):
        entry = json.loads(json.dumps(document["materials"][old]))
        factor = entry["pbrMetallicRoughness"].get("baseColorFactor", [1.0, 1.0, 1.0, 1.0])
        entry["pbrMetallicRoughness"]["baseColorFactor"] = [1.0, 1.0, 1.0, factor[3]]
        for slot in [entry["pbrMetallicRoughness"].get(k) for k in ("baseColorTexture", "metallicRoughnessTexture")] + \
                [entry.get(k) for k in ("normalTexture", "occlusionTexture", "emissiveTexture")]:
            if slot is not None:
                slot["index"] = remap("texture", out["textures"], slot["index"], texture)
        return entry

    meshes, nodes, cell_extras = [], [], []
    for (cell_id, kind) in sorted(buckets):
        primitives = []
        low = np.full(3, np.inf)
        high = np.full(3, -np.inf)
        for key in sorted(buckets[(cell_id, kind)], key=lambda k: material_by_key[k]):
            parts = buckets[(cell_id, kind)][key]
            offsets = np.cumsum([0] + [len(p[0]) for p in parts[:-1]])
            position = np.concatenate([p[0] for p in parts])
            low, high = np.minimum(low, position.min(axis=0)), np.maximum(high, position.max(axis=0))
            attributes = {
                "POSITION": builder.accessor(position, "VEC3", 34962, with_bounds=True),
                "NORMAL": builder.accessor(np.concatenate([p[1] for p in parts]), "VEC3", 34962),
                "COLOR_0": builder.accessor(np.concatenate([p[3] for p in parts]), "VEC4", 34962),
            }
            if any(p[2] is not None for p in parts):
                uv = np.concatenate([p[2] if p[2] is not None else np.zeros((len(p[0]), 2), np.float32) for p in parts])
                attributes["TEXCOORD_0"] = builder.accessor(uv, "VEC2", 34962)
            index = np.concatenate([p[4] + np.uint32(o) for p, o in zip(parts, offsets)]).astype(np.uint32)
            primitives.append({
                "attributes": attributes, "mode": 4,
                "indices": builder.accessor(index, "SCALAR", 34963),
                "material": remap("material", out["materials"], material_by_key[key], material),
            })
        meshes.append({"primitives": primitives})
        name = f"{kind} {cell_id[0]},{cell_id[1]}"
        nodes.append({"mesh": len(meshes) - 1, "name": name, "extras": {
            "kind": kind, "cell": list(cell_id),
            "bounds_min": [round(float(v), 3) for v in low], "bounds_max": [round(float(v), 3) for v in high]}})
        cell_extras.append(name)

    root = {"name": "carsym-city", "rotation": document["nodes"][0]["rotation"], "children": list(range(1, len(nodes) + 1))}
    out["nodes"] = [root] + nodes
    out["meshes"] = meshes
    out["scenes"] = [{"nodes": [0], "extras": {
        "carsym_frame": frame,
        "carsym_city": {"preset": preset, "packed": True, "vertex_colour_encoding": "srgb", "cell_metres": cell, "sidewalks": sidewalks,
                        "primitives_kept": kept, "materials": len(out["materials"]), "meshes": len(meshes),
                        "dropped": dict(sorted(dropped.items()))}}}]
    out["scene"] = 0
    write_glb(destination, out, builder.binary())
    return {"meshes": len(meshes), "materials": len(out["materials"]), "images": len(out["images"]),
            "kept": kept, "dropped_primitives": sum(dropped.values())}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("source")
    parser.add_argument("destination")
    parser.add_argument("--preset", required=True, choices=("cc0", "local-carla"))
    parser.add_argument("--cell", type=float, default=128.0)
    parser.add_argument("--no-sidewalks", action="store_true")
    arguments = parser.parse_args()
    print(pack(arguments.source, arguments.destination, arguments.preset, arguments.cell, not arguments.no_sidewalks))


if __name__ == "__main__":
    main()
