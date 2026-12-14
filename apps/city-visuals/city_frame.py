#!/usr/bin/env python3
"""Moves an OSM2World glb into the CarSym local frame (metres, X east, Y north, Z up).

    city_frame.py in.glb out.glb --project-origin 41.39199,2.16597 \
        --bbox 41.3895,2.1625,41.3945,2.1695 --margin 25

Every vertex goes OSM2World tangent plane -> latitude/longitude -> the projection
of apps/osm2xodr (see frame.py), so `out.glb` lines up with the `.xodr` and the
`.carsymmap` of the same area. Objects (glTF nodes with a mesh) whose centre lies
more than `--margin` metres outside `--bbox` are dropped. The vertex data stays
Z-up; objects, materials and images are written in a canonical order (OSM2World's own order
depends on thread timing), so two runs over the same input give the same bytes; the root node carries the rotation to glTF's Y-up so any viewer shows it the
right way up (the scene `extras.carsym_frame` says so). Deterministic: no clocks,
no randomness, objects keep the input order.
"""

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from frame import Frame, Project  # noqa: E402
from glbio import BufferBuilder, accessor_array, image_bytes, read_glb, write_glb  # noqa: E402

Z_UP_TO_Y_UP = [-0.7071067811865476, 0.0, 0.0, 0.7071067811865476]


def convert(src, dst, project_origin, bbox=None, margin=25.0):
    document, binary = read_glb(src)
    scene = document["scenes"][document.get("scene", 0)]
    origin = scene["extras"]["origin"]
    frame = Frame((origin["lat"], origin["lon"]), project_origin)
    limits = None
    if bbox:
        south, west, north, east = bbox
        project = Project(*project_origin)
        x0, y0 = (float(v) for v in project.forward(south, west))
        x1, y1 = (float(v) for v in project.forward(north, east))
        limits = (x0 - margin, y0 - margin, x1 + margin, y1 + margin)
    for node in document["nodes"]:
        if any(key in node for key in ("matrix", "translation", "rotation", "scale")):
            raise ValueError("a node with its own transform: this converter handles OSM2World's flat scene only")

    # 1. transform and cull every object, remembering a canonical sort key: OSM2World
    #    writes nodes, materials and images in a thread-dependent order
    objects = []
    for node in document["nodes"]:
        if "mesh" not in node:
            continue
        prims = []
        for primitive in document["meshes"][node["mesh"]]["primitives"]:
            position = frame.positions(accessor_array(document, binary, primitive["attributes"]["POSITION"]))
            prims.append((primitive, position))
        every = np.concatenate([p for _, p in prims])
        centre = (every.min(axis=0) + every.max(axis=0)) / 2.0
        if limits and not (limits[0] <= centre[0] <= limits[2] and limits[1] <= centre[1] <= limits[3]):
            continue
        names = tuple(sorted(document["materials"][p["material"]].get("name", "") for p, _ in prims if "material" in p))
        key = (node.get("extras", {}).get("osmId", ""), tuple(round(float(v), 3) for v in centre),
               len(every), names)
        objects.append((key, node, prims))
    objects.sort(key=lambda item: item[0])
    dropped = sum(1 for n in document["nodes"] if "mesh" in n) - len(objects)

    # 2. emit in that order; materials, textures, samplers and images numbered by first use
    out = {"asset": {"version": "2.0", "generator": "carsym city_frame.py over " + document["asset"].get("generator", "?")}}
    builder = BufferBuilder(out)
    out["materials"], out["textures"], out["samplers"], out["images"] = [], [], [], []
    material_ids, texture_ids, sampler_ids, image_ids = {}, {}, {}, {}

    def remap(table, source, old, build):
        if old not in table:
            table[old] = len(source)
            source.append(build(old))
        return table[old]

    def image(old):
        entry = {k: v for k, v in document["images"][old].items() if k != "bufferView"}
        entry["bufferView"] = builder.image(image_bytes(document, binary, old))
        return entry

    def texture(old):
        entry = dict(document["textures"][old])
        if "sampler" in entry:
            entry["sampler"] = remap(sampler_ids, out["samplers"], entry["sampler"],
                                     lambda i: dict(document["samplers"][i]))
        if "source" in entry:
            entry["source"] = remap(image_ids, out["images"], entry["source"], image)
        return entry

    def material(old):
        entry = json.loads(json.dumps(document["materials"][old]))
        slots = [entry.get("pbrMetallicRoughness", {}).get(k) for k in ("baseColorTexture", "metallicRoughnessTexture")]
        slots += [entry.get(k) for k in ("normalTexture", "occlusionTexture", "emissiveTexture")]
        for slot in slots:
            if slot is not None:
                slot["index"] = remap(texture_ids, out["textures"], slot["index"], texture)
        return entry

    meshes, nodes = [], []
    kept = len(objects)
    for _key, node, prims in objects:
        out_prims = []
        for primitive, position in prims:
            attrs = primitive["attributes"]
            new = {"POSITION": builder.accessor(position.astype(np.float32), "VEC3", 34962, with_bounds=True)}
            if "NORMAL" in attrs:
                normals = frame.directions(accessor_array(document, binary, attrs["NORMAL"]))
                new["NORMAL"] = builder.accessor(normals.astype(np.float32), "VEC3", 34962)
            for name in ("TEXCOORD_0", "TEXCOORD_1", "COLOR_0"):
                if name in attrs:
                    data = accessor_array(document, binary, attrs[name])
                    kind = {2: "VEC2", 3: "VEC3", 4: "VEC4"}[data.shape[1]]
                    new[name] = builder.accessor(data.astype(np.float32), kind, 34962)
            entry = {"attributes": new, "mode": primitive.get("mode", 4)}
            if "material" in primitive:
                entry["material"] = remap(material_ids, out["materials"], primitive["material"], material)
            if "indices" in primitive:
                entry["indices"] = builder.accessor(
                    accessor_array(document, binary, primitive["indices"]).astype(np.uint32), "SCALAR", 34963)
            out_prims.append(entry)
        meshes.append({"primitives": out_prims})
        child = {"mesh": len(meshes) - 1}
        if node.get("name"):
            child["name"] = node["name"]
        if node.get("extras"):
            child["extras"] = node["extras"]
        nodes.append(child)

    root = {"name": "carsym-city", "rotation": Z_UP_TO_Y_UP, "children": list(range(1, len(nodes) + 1))}
    out["nodes"] = [root] + nodes
    out["meshes"] = meshes
    out["scenes"] = [{"nodes": [0], "extras": {"carsym_frame": {
        "vertex_frame": "metres, X east, Y north, Z up, right-handed, as apps/osm2xodr project.rs",
        "projection_origin_lat_lon": list(project_origin),
        "root_node_rotation": "rotates Z-up vertex data to glTF Y-up for viewers",
        "source_origin_lat_lon": [origin["lat"], origin["lon"]]}}}]
    out["scene"] = 0
    write_glb(dst, out, builder.binary())
    return {"kept": kept, "dropped": dropped}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("source")
    parser.add_argument("destination")
    parser.add_argument("--project-origin", required=True, help="LAT,LON of the .xodr frame")
    parser.add_argument("--bbox", help="S,W,N,E in degrees; drop objects outside it plus the margin")
    parser.add_argument("--margin", type=float, default=25.0)
    arguments = parser.parse_args()
    origin = tuple(float(v) for v in arguments.project_origin.split(","))
    bbox = tuple(float(v) for v in arguments.bbox.split(",")) if arguments.bbox else None
    print(convert(arguments.source, arguments.destination, origin, bbox, arguments.margin))


if __name__ == "__main__":
    main()
