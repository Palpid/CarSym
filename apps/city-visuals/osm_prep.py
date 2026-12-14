#!/usr/bin/env python3
"""Adds deterministic per-building look tags to an OSM extract, for OSM2World.

    osm_prep.py in.osm out.osm --preset cc0

For every building way and building multipolygon (`building`, `building:part`) a hash of
the OSM id picks a facade material, a wall colour, a roof material and a roof colour from
the preset (apps/city-visuals/presets.py) and writes them as `building:material`,
`building:colour`, `roof:material` and `roof:colour`, unless the mapper already set them.
A building with no `building:levels` or `height` gets 3 to 7 levels from the same hash.
Nothing here is random or clock-dependent: the same input gives the same output bytes.
This only rewrites our local working copy; the OpenStreetMap data stays ODbL (docs/CITY_VISUALS.md).
"""

import argparse
import hashlib
import sys
from pathlib import Path

from lxml import etree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from presets import PRESETS, ROOF_COLOURS, WALL_COLOURS  # noqa: E402


def digest(kind, osm_id, salt):
    return int.from_bytes(hashlib.sha256(f"{salt}:{kind}{osm_id}".encode()).digest()[:8], "big")


def pick(options, value):
    """Weighted pick; options is a list of (item, weight)."""
    total = sum(w for _, w in options)
    point = value % total
    for item, weight in options:
        if point < weight:
            return item
        point -= weight
    return options[-1][0]


def jitter(hex_colour, value):
    """A few per cent of brightness variation so two buildings never share an exact tone."""
    scale = 0.93 + (value % 1000) / 1000 * 0.14
    r, g, b = (int(hex_colour[i:i + 2], 16) for i in (1, 3, 5))
    return "#%02x%02x%02x" % tuple(min(255, int(c * scale)) for c in (r, g, b))


def prepare(source, destination, preset):
    config = PRESETS[preset]
    tree = etree.parse(str(source))
    counts = {}
    for element in tree.getroot():
        if element.tag not in ("way", "relation"):
            continue
        tags = {t.get("k"): t for t in element.findall("tag")}
        if "building" not in tags and "building:part" not in tags:
            continue
        if element.tag == "relation" and (tags.get("type") is None or tags["type"].get("v") != "multipolygon"):
            continue
        kind = element.tag[0]
        osm_id = element.get("id")
        h = [digest(kind, osm_id, i) for i in range(6)]

        def put(key, value):
            if key not in tags:
                tag = etree.SubElement(element, "tag", k=key, v=value)
                tags[key] = tag

        is_roof_part = tags.get("building:part") is not None and tags["building:part"].get("v") == "roof"
        facade = pick(config["facades"], h[0])
        put("building:material", facade)
        put("building:colour", jitter(WALL_COLOURS[h[1] % len(WALL_COLOURS)], h[2]))
        roof = pick(config["roofs"], h[3])
        put("roof:material", roof)
        put("roof:colour", jitter(ROOF_COLOURS[h[4] % len(ROOF_COLOURS)], h[5]))
        if "building:levels" not in tags and "height" not in tags and not is_roof_part:
            put("building:levels", str(3 + h[2] % 5))
            counts["levels_added"] = counts.get("levels_added", 0) + 1
        counts[facade] = counts.get(facade, 0) + 1
    tree.write(str(destination), xml_declaration=True, encoding="UTF-8")
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("source")
    parser.add_argument("destination")
    parser.add_argument("--preset", required=True, choices=sorted(PRESETS))
    arguments = parser.parse_args()
    print(prepare(arguments.source, arguments.destination, arguments.preset))


if __name__ == "__main__":
    main()
