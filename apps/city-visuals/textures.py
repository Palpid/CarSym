#!/usr/bin/env python3
"""Builds OSM2World texture directories (`<Name>/<Name>_Color.jpg`, `_Normal.jpg`, `_ORM.jpg`).

    textures.py cc0   --zips data/raw/city/cc0 --out data/raw/city/styles/cc0/textures
    textures.py carla --package data/raw/carla-content/art/town05.carsymart \
                      --out data/raw/city/styles/local-carla/textures

`cc0` unpacks the ambientCG zips listed in assets/city-visuals/cc0-textures.json
(Color, NormalGL, Roughness, optional AmbientOcclusion and Metalness).
`carla` reads the tileable sets named in assets/city-visuals/carla-texture-ids.json out of a
LOCAL art package. Its output is for the owner's personal local use: it is written only
below data/raw/ (or outside the repository), never committed and never distributed (docs/CITY_VISUALS.md).
OSM2World packs occlusion, roughness and metalness in the R, G and B channels of the `_ORM` map.
Output bytes depend only on the inputs and the Pillow version.
"""

import argparse
import io
import json
import sys
import tarfile
import zipfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]


def save_jpeg(image, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    image.convert("RGB").save(path, "JPEG", quality=90, subsampling=0)


def pack_orm(occlusion, roughness, metalness, size):
    ao = occlusion.convert("L").resize(size) if occlusion else Image.new("L", size, 255)
    ro = roughness.convert("L").resize(size) if roughness else Image.new("L", size, 200)
    me = metalness.convert("L").resize(size) if metalness else Image.new("L", size, 0)
    return Image.merge("RGB", (ao, ro, me))


def cc0(zips, out):
    catalogue = json.loads((ROOT / "assets/city-visuals/cc0-textures.json").read_text())
    for entry in catalogue["textures"]:
        name = entry["name"]
        archive = zipfile.ZipFile(Path(zips) / Path(entry["download"]).name.split("file=")[-1])
        members = {Path(n).name: n for n in archive.namelist()}

        def load(suffix):
            for candidate in (f"{name}_1K-JPG_{suffix}.jpg", f"{name}_1K-JPG_{suffix}.png"):
                if candidate in members:
                    return Image.open(io.BytesIO(archive.read(members[candidate]))).copy()
            return None

        colour, normal = load("Color"), load("NormalGL")
        save_jpeg(colour, Path(out) / name / f"{name}_Color.jpg")
        save_jpeg(normal, Path(out) / name / f"{name}_Normal.jpg")
        orm = pack_orm(load("AmbientOcclusion"), load("Roughness"), load("Metalness"), colour.size)
        save_jpeg(orm, Path(out) / name / f"{name}_ORM.jpg")
        print("texture", name, colour.size)


def swap_red_blue(image):
    r, g, b = image.convert("RGB").split()
    return Image.merge("RGB", (b, g, r))


def carla(package, out):
    sets = json.loads((ROOT / "assets/city-visuals/carla-texture-ids.json").read_text())["sets"]
    tar = tarfile.open(package, "r:")

    def load(texture):
        if not texture:
            return None
        return Image.open(io.BytesIO(tar.extractfile(f"textures/{texture}.png").read())).copy()

    for entry in sets:
        # The PNGs of the art package hold red and blue the wrong way round (docs/CITY_VISUALS.md,
        # "Channel order"): every map of a set is swapped back, colour, normal and ORM alike.
        colour = swap_red_blue(load(entry["base_color"])) if entry.get("swap_red_blue") else load(entry["base_color"])
        name = entry["name"]
        normal = load(entry.get("normal"))
        if normal:  # Unreal stores DirectX-style normals (green down), OSM2World wants OpenGL-style
            if entry.get("swap_red_blue"):
                normal = swap_red_blue(normal)
            r, g, b = normal.convert("RGB").split()
            normal = Image.merge("RGB", (r, g.point(lambda v: 255 - v), b))
        orm_source = load(entry.get("orm"))
        if orm_source and entry.get("swap_red_blue"):
            orm_source = swap_red_blue(orm_source)
        save_jpeg(colour, Path(out) / name / f"{name}_Color.jpg")
        if normal:
            save_jpeg(normal, Path(out) / name / f"{name}_Normal.jpg")
        if orm_source:
            save_jpeg(orm_source, Path(out) / name / f"{name}_ORM.jpg")
        print("texture", name, colour.size)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    one = sub.add_parser("cc0")
    one.add_argument("--zips", required=True)
    one.add_argument("--out", required=True)
    two = sub.add_parser("carla")
    two.add_argument("--package", required=True)
    two.add_argument("--out", required=True)
    arguments = parser.parse_args()
    if arguments.command == "cc0":
        cc0(arguments.zips, arguments.out)
    else:
        target = Path(arguments.out).resolve()
        if target.is_relative_to(ROOT) and not target.is_relative_to(ROOT / "data" / "raw"):
            sys.exit("refusing to write CARLA textures inside the repository but outside data/raw/")
        carla(arguments.package, arguments.out)


if __name__ == "__main__":
    main()
