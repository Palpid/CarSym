"""The two style presets of the city-visuals pipeline.

`cc0` uses only ambientCG textures (CC0 1.0, assets/city-visuals/cc0-textures.json) and is the
distributable default. `local-carla` swaps in the few tileable sets of a local CARLA art
package (assets/city-visuals/carla-texture-ids.json) for the owner's personal use; its output
stays below data/raw/ and is never committed or distributed.

A preset has
* `materials`: OSM2World material definitions (property name -> value), written to the
  style .properties file; custom names (FACADE_*, ROOF_*) are picked per building by
  `osm_prep.py` through the `building:material` / `roof:material` tags;
* `facades`, `roofs`: weighted choices of those names;
* `wall_colours`, `roof_colours`: palettes (Eixample stucco, stone and brick tones).
"""

WALL_COLOURS = [
    "#e2cf9f", "#d3ba85", "#dcc08f", "#c79f6e", "#d49a80", "#c4896a", "#e6dcc2",
    "#b4ac98", "#d0be94", "#c2ae8b", "#dcb878", "#c8827a", "#aea48c", "#e0cdb0",
]
ROOF_COLOURS = ["#706d68", "#7f776d", "#5f5c58", "#877d72", "#918979"]


def textured(name, directory, size, colorable=False, ground=False, width=None, height=None):
    prefix = f"material_{name}_texture0_"
    out = {
        prefix + "dir": f"@TEXTURES@/{directory}",
        prefix + "width": str(width or size),
        prefix + "height": str(height or size),
    }
    if colorable:
        out[prefix + "colorable"] = "true"
    if ground:
        out[prefix + "coord_function"] = "GLOBAL_X_Z"
    return out


def build(facade_sets, roof_sets, road, sidewalk, ground_set):
    """facade_sets: list of (custom name, texture dir, tile size m, colorable, weight)."""
    materials = {}
    for name, directory, size, colorable, _weight in facade_sets:
        materials.update(textured(name, directory, size, colorable))
    for name, directory, size, colorable, _weight in roof_sets:
        materials.update(textured(name, directory, size, colorable))
    # replace the defaults OSM2World picks when a building has no tag of its own
    materials.update(textured("BUILDING_DEFAULT", facade_sets[0][1], facade_sets[0][2], True))
    materials.update(textured("ROOF_DEFAULT", roof_sets[0][1], roof_sets[0][2], True))
    # our own balcony-window texture (make_windows.py), one per 3.0 m of facade and 3.1 m of floor
    materials.update(textured("BUILDING_WINDOWS", "EixampleWindows", 3.0, False, False, 3.0, 3.1))
    materials["material_BUILDING_WINDOWS_texture0_widthPerEntity"] = "3.0"
    materials["material_BUILDING_WINDOWS_texture0_heightPerEntity"] = "3.1"
    materials.update(textured("ASPHALT", road, 3.0, False, True))
    materials.update(textured("PAVING_STONE", sidewalk, 2.4, False, True))
    materials.update(textured("CONCRETE", sidewalk, 2.4, False, True))
    if ground_set:
        for name in ("GRASS", "EARTH", "TERRAIN_DEFAULT"):
            materials.update(textured(name, ground_set, 2.0, False, True))
    return {
        "materials": materials,
        "facades": [(n, w) for n, _d, _s, _c, w in facade_sets],
        "roofs": [(n, w) for n, _d, _s, _c, w in roof_sets],
    }


PRESETS = {
    "cc0": {
        **build(
            facade_sets=[
                ("FACADE_STUCCO_A", "Plaster001", 3.0, True, 22),
                ("FACADE_STUCCO_B", "Plaster003", 3.0, True, 22),
                ("FACADE_PAINTED", "PaintedPlaster017", 3.0, True, 16),
                ("FACADE_WEATHERED", "PaintedPlaster006", 3.0, True, 12),
                ("FACADE_STONE", "Concrete034", 2.5, True, 10),
                ("FACADE_BRICK_A", "Bricks059", 1.6, False, 9),
                ("FACADE_BRICK_B", "Bricks085", 1.6, False, 9),
            ],
            roof_sets=[
                ("ROOF_FLAT_CONCRETE", "Concrete036", 3.0, True, 78),
                ("ROOF_TILE_TERRACOTTA", "RoofingTiles012A", 2.4, False, 13),
                ("ROOF_TILE_DARK", "RoofingTiles013A", 2.4, False, 9),
            ],
            road="Asphalt031", sidewalk="PavingStones133", ground_set="Ground037"),
        "texture_root_name": "cc0",
    },
    "local-carla": {
        **build(
            facade_sets=[
                ("FACADE_WALL_CARLA", "CarlaWall", 3.0, True, 70),
                ("FACADE_BRICK_CARLA", "CarlaBrick", 1.8, False, 30),
            ],
            roof_sets=[
                ("ROOF_FLAT_CARLA", "CarlaAsphalt", 3.0, True, 100),
            ],
            road="CarlaAsphalt", sidewalk="CarlaSidewalk", ground_set=None),
        "texture_root_name": "local-carla",
    },
}
