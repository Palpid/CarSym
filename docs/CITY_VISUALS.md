# City visuals from OpenStreetMap (spike H3-14)

Question: can OSM2World give the Eixample a good-looking 3D city that lines up with the roads of
`assets/maps/eixample`, to be shown later by Godot as a presentation layer, never read by the simulation?
Short answer: **yes, as an offline generator** (recommendation at the end). Nothing in the simulation,
the server, the CLI or the MCP server depends on any of this; the Godot node is a follow-up (H3-15) and
was not built in this spike. Everything downloaded or generated lives in `data/raw/` (git-ignored) or
`target/tmp/`; no jar, glb, texture or OSM data is committed.

## What was built

| Piece | Where |
|---|---|
| OSM2World fetch, pinned by SHA-256 | `ci/fetch-osm2world.sh` |
| CC0 texture fetch, pinned by SHA-256 | `ci/fetch-city-textures.sh`, list in `assets/city-visuals/cc0-textures.json` |
| Whole pipeline for one style preset | `ci/build-city.sh cc0` or `ci/build-city.sh local-carla` |
| Headless renders (Godot + xvfb, llvmpipe) | `ci/render-city.sh <preset>`, harness in `apps/city-visuals/render/` |
| OSM tags per building (deterministic variety) | `apps/city-visuals/osm_prep.py`, palettes and material sets in `presets.py` |
| OSM2World style (materials) generator | `apps/city-visuals/make_style.py` |
| Texture directories from ambientCG zips / the local CARLA package | `apps/city-visuals/textures.py` |
| Our own balcony-window texture (no third-party pixels) | `apps/city-visuals/make_windows.py` |
| glb to the project frame (and canonical order) | `apps/city-visuals/city_frame.py`, maths in `frame.py`, `glbio.py` |
| Alignment measurements against the `.xodr` | `apps/city-visuals/align_check.py` |
| Export-boundary check for the local-only preset | `ci/check-assets-manifest.py` (`city_art_problems`) and its tests |

Everything is Python (numpy, lxml, Pillow) plus a JVM; no Rust, no new dependency in any core crate.

## OSM2World: version, licence, what it emits

- Source: <https://github.com/tordanik/OSM2World>. The `LICENSE.txt` inside the release zip (SHA-256
  `d9c3557b2b6be171ad0694d9d6124181b80ad4037711d8bbe17d45f915284493`) is the MIT licence, "Copyright 2010-2026 OSM2World
  contributors", and GitHub reports MIT for the repository. The default style repository
  (`OSM2World-default-style`, the textures shipped in the zip) is CC0-1.0.
- The project publishes no tags and no GitHub releases. The download page (<https://osm2world.org/download/>) links a
  moving "latest" zip and a fixed 0.4.0 zip. **Used: the "latest" zip of 2026-11-11 (jar manifest
  `0.5.0-SNAPSHOT`), 472 703 603 bytes, SHA-256 `c658cdc3c8c2afc5334acf548b4fa4f37f8d10fef8b3281f77fce982e30daff1`.**
  Pinned by content, not by URL: if the site rotates the file, `ci/fetch-osm2world.sh` fails on the checksum and a person
  re-pins. `OSM2WORLD_VERSION=0.4.0` selects the tagged release (SHA-256 `c05b3792...b899`, 2025-01-21): its glb writer ran out
  of memory at 3 GB with the default level of detail, so the snapshot is the working choice. The zip also carries 121
  third-party jars (JOGL, Guava, Gson...) under their own licences; the tool is used offline and not redistributed.
- Runtime: OpenJDK 27.0.1.1 was already installed (the jar is built for Java 25). Nothing was installed, no sudo.
- Command line: `java -Xmx8G --add-exports ... -jar OSM2World.jar convert -i extract.osm --config standard.properties
  --config style.properties --lod 2 -o city.glb`. Input `.osm` (the pbf cut needs `osmium`, already used by `docs/OSM_IMPORT.md`).
- **Output conventions** (measured on the Eixample run):
  - glTF 2.0 binary, **Y up, X east, Z south** (north is -Z), metres, in a WGS84 **tangent plane at the scene origin**,
    which OSM2World takes from the data (here 41.3944521 N, 2.1564051 E; `scenes[0].extras.origin`). It is not our origin.
  - One flat scene, one node per OSM object, no node transforms, no tiling (3D Tiles output exists but was not used).
    Node `extras.osmId` is set for roads, trees and furniture but **not for buildings**; buildings are the nodes without one.
  - One material per colour (about 1 100 here), `COLOR_0` vertex colours on walls, `alphaMode MASK` on windows, embedded PNG/JPEG.
  - Ground is z = 0 everywhere (no elevation data); building bases sit at 0 m, walls start 5 cm outside the outline.
  - **Level of detail matters a lot.** `--lod 4` (the default) models window frames in 3D: 18.0 M vertices and a **637 MB glb**
    in 98 s. `--lod 2` draws windows as textures: **278 k vertices, 18.5 MB**, 20 s. LOD 0 and 1 drop windows (12.3 MB).
    The pipeline uses LOD 2 (`CITY_LOD`).
- It emits buildings (with `building:part`, levels, roofs), roads with markings and kerbs, sidewalks, trees (billboard
  crowns), street furniture and terrain. The roads are redundant with the `.xodr` (and wider: 76.8 k m2 against 40.7 k m2
  of lanes), so the Godot side should drop them (see the design).

## Pipeline

```
data/raw/cataluna-latest.osm.pbf --osmium (smart, a bit wider than the map)--> eixample-city.osm
   --osm_prep.py (per-building material, colour, roof, levels, from a hash of the OSM id)--> city-prepared.osm
   --OSM2World (standard.properties + generated style.properties, --lod 2)--> city-osm2world.glb
   --city_frame.py (frame, cull to the map plus 25 m, canonical order)--> city-<preset>.glb
   --align_check.py (against the .xodr)--> alignment.json
```

Input: the same Geofabrik snapshot of 2026-12-10 that made `eixample.carsymmap` (no new request). The cut is
2.1620,41.3890,2.1700,41.3950 (W,S,E,N), 3 449 ways and 498 relations including 2 382 building outlines. Frame origin
41.39199 N, 2.16597 E, read from the `geoReference` of the regenerated `.xodr` (the importer's default, the centre of
the roads rounded to 1e-5 degrees).

## Alignment

`city_frame.py` sends every vertex through OSM2World's tangent plane, exact inverse to latitude/longitude, then through
the first-order projection of `apps/osm2xodr/src/project.rs` (re-implemented in `frame.py`), so the two different planes
and origins cannot leave an offset. The result is Z-up, X east, Y north, right-handed, like the `.xodr`. The root glTF
node carries the Z-up to Y-up rotation, so any viewer shows the city upright; the vertex data stays in the project frame
(`scenes[0].extras.carsym_frame` says so). `align_check.py` measures four things (full report in `alignment.json`):

| Check | Result (`cc0` run) |
|---|---|
| A. wall-bottom vertices (31 011) against the OSM building outlines projected directly | median 1.2 mm; 75 % within 5 cm and 95 % within 5.1 cm (the 5 cm is OSM2World's own wall offset); mean offset east/north 0.4 mm, -0.2 mm. The tail (p99 14.5 m) is walls of outlines that are not closed ways (multipolygon holes, courtyards), which the check does not load |
| B. OSM2World road surface against the `.xodr` road surface, cross-correlation over shifts | best shift **(-0.03 m, +0.06 m)**, no systematic offset. IoU at zero shift 0.42 only because OSM2World roads include sidewalks and use real widths while the `.xodr` has generated lanes |
| C. building roofs (212 478 m2) lying on `.xodr` road surface (40 670 m2) | **87 m2**: 0.04 % of the roofs, 0.21 % of the road |
| D. 22 873 building-outline samples within 30 m of a road edge | median setback 17.4 m, p5 4.2 m; 178 of 38 287 samples (0.46 %) fall on the road surface, because the generated `.xodr` lane counts and widths (3.25-3.5 m per lane) are wider than the real street in some places (not a frame error) |

No systematic offset or rotation was found, so nothing needed a correction in the converter. Caveat: a flat plane
with z = 0 is used on both sides; with real elevation both would need the same ground model.

## Look

Default OSM2World (LOD 2, `standard.properties`): flat cream walls, a pink roof colour with visible moire, small dark
windows, bluish asphalt (`target/tmp/city/default-*.png` were made with the same harness). To improve it without
changing OSM2World:

1. **Materials and textures by config.** `standard.properties` maps every material (`ASPHALT`, `BUILDING_DEFAULT`,
   `ROOF_DEFAULT`, `PAVING_STONE`, `BUILDING_WINDOWS`, ...) to a directory with `<Name>_Color`, `_Normal`, `_ORM` maps and a tile size
   in metres; `colorable = true` multiplies by the building colour. Custom materials can be defined with any name and picked
   per building through the `building:material` and `roof:material` tags (`BuildingPart.buildMaterial` falls back to the
   style's materials by name).
2. **Variety per building, deterministic.** `osm_prep.py` hashes the OSM id (SHA-256, no randomness) and writes
   `building:material` (7 facade materials for `cc0`: 2 stuccos, smooth paint, weathered plaster, light stone, 2 bricks),
   `building:colour` (14 Eixample ochre, sand, salmon, grey and cream tones with a +-7 % brightness jitter), `roof:material`
   (78 % flat concrete, 13 % terracotta tile, 9 % dark tile), `roof:colour`, and 3-7 `building:levels` where the mapper
   gave none (138 buildings). Floor counts of the other buildings are the OSM ones (6-10 levels in the Eixample).
3. **Windows.** OSM2World's window is a dark rectangle. `make_windows.py` draws our own tall balcony door (stone surround,
   green wood leaves with glass sheen, open louvred shutters, black railing over a slab) with normal and ORM maps; it
   replaces `BUILDING_WINDOWS` in both presets. It is plain drawing code, so it carries no third-party licence.
4. **Ground.** Asphalt, sidewalk slabs, concrete and grass are replaced the same way. (Real Barcelona sidewalks are the
   grey "panot" tile; no suitable CC0 texture was found, `PavingStones133` slabs stand in.)
5. **Roofs.** Roof shapes come from OSM (`roof:shape`: two flats in 2 382 buildings), so almost all roofs are flat, which is
   right for the Eixample; attic parts (`building:part=roof`, 235) are built by OSM2World as they are.
6. **Not done:** ground-floor shopfronts, awnings, chimneys and rooftop clutter, trees other than OSM2World's, sky and
   lighting (the harness has its own sun and sky; the game has its own).

### Preset `cc0` (distributable default)

ambientCG assets only, 1K JPG, converted to OSM2World's `_Color/_Normal/_ORM` layout (`textures.py`; the ORM map packs
ambientCG AmbientOcclusion, Roughness and Metalness). Licence of the site: <https://docs.ambientcg.com/license/> ("All
ambientCG assets are provided under the Creative Commons CC0 1.0 Universal License"); each asset page was fetched on
2026-12-14 and names CC0. Hash = SHA-256 of the downloaded zip.

| Asset | Used for | Page | Licence | SHA-256 of the zip |
|---|---|---|---|---|
| Plaster001 | facade stucco (tinted) | <https://ambientcg.com/view?id=Plaster001> | CC0-1.0 | `944b4831016e42ace4a89422e4e7190912ca2f7fed6f561354c48ec7bb54d3a4` |
| Plaster003 | facade rough stucco (tinted) | <https://ambientcg.com/view?id=Plaster003> | CC0-1.0 | `3a47249643273c82c53d8d31c9caef43aec940a4c926cf0c74858a8e96631bf1` |
| PaintedPlaster017 | facade smooth paint (tinted) | <https://ambientcg.com/view?id=PaintedPlaster017> | CC0-1.0 | `bae0380d82b6ccac8943b4980417cb3c9de5c896218339c108056f1dfb8e886c` |
| PaintedPlaster006 | facade weathered plaster (tinted) | <https://ambientcg.com/view?id=PaintedPlaster006> | CC0-1.0 | `fd622afe5f601f3f31eb5c1ab1484dba99b698b857d70b7820a31d7275f74ded` |
| Bricks059 | facade brick | <https://ambientcg.com/view?id=Bricks059> | CC0-1.0 | `847dd2e4932563bbb67fdc2bad3cc08db72d74b3e81d242f31b663d8a3ea744b` |
| Bricks085 | facade brick | <https://ambientcg.com/view?id=Bricks085> | CC0-1.0 | `93202c41a65e6932e77c7c42519ee5433b90150427ae726042c616c188e570a0` |
| Concrete034 | facade light stone (tinted) | <https://ambientcg.com/view?id=Concrete034> | CC0-1.0 | `5839d284d94ffb8d2a56df742ec522b13dd311c52dbd42b8fd33f0409ceedb81` |
| Concrete036 | flat roof (tinted) | <https://ambientcg.com/view?id=Concrete036> | CC0-1.0 | `fc46d520135bb9c8aec364ea2694a4794facd58bee1c124b3f64f119a9b74603` |
| RoofingTiles012A | terracotta roof tiles | <https://ambientcg.com/view?id=RoofingTiles012A> | CC0-1.0 | `ab6ac400cd849c76c636912186bfda8feab2b055fa107c5dbea0d3ebbaadd9cb` |
| RoofingTiles013A | dark roof tiles | <https://ambientcg.com/view?id=RoofingTiles013A> | CC0-1.0 | `d2718f7b70f61b14ce68a8682f26ee9386223a530687d09428c6025fc4925101` |
| Asphalt031 | road asphalt | <https://ambientcg.com/view?id=Asphalt031> | CC0-1.0 | `f98114b8fb083fc65925c3b4568b131e37c9a23357d432a16e59676dbc69f964` |
| PavingStones133 | sidewalk slabs | <https://ambientcg.com/view?id=PavingStones133> | CC0-1.0 | `1fb6fbf8750aa8356aa1ce70b7c744cd1f4a0842e85f5018c65155ac1a361138` |
| Ground037 | grass and earth | <https://ambientcg.com/view?id=Ground037> | CC0-1.0 | `4e69db2b7251b1736fa70fe6fe4ab80d64bd220117dd5dd4c7caaead51c2574e` |

Same data in `assets/city-visuals/cc0-textures.json` and the manifest record `city-visuals-cc0-textures` (`cleared`, documented,
`ships_in_distribution: false` for now because no Godot node ships them). CC0 needs no credit; the credits screen can name
ambientCG anyway. Trees and the other models and textures that OSM2World ships (default style, CC0) were not changed.

### Preset `local-carla` (personal local use only)

Four **tileable** sets from `data/raw/carla-content/art/town05.carsymart` (owner-approved personal use, as for vehicles):
brick (`MI_Brick04Block05_Opt`, 2048), asphalt (`Assets_Materials_Asphalt1`, 2048), grey wall (`M_Block04Wall_1`, 512) and sidewalk
(`MI_WetSideWalk_3`, 512). Ids only are listed in `assets/city-visuals/carla-texture-ids.json` (no CARLA bytes in the repository);
the manifest record `city-visuals-carla-textures-local-only` is `restricted`, third-party content `unknown`, never shipped.
`ci/check-assets-manifest.py` now fails if anything named `*local-carla*` (directory, texture, style, glb) exists outside `data/raw/`
or if `ci/package-linux.sh` names it; `ci/package-linux.sh`'s own `forbidden=` filter (`carla`) already rejects such names in a
distribution. Findings, honestly:

- **Most CARLA building textures are not usable.** The facade materials (`Block01/04/05`, `Office01/02`, `Skycraper*`, `Wall03/12/13`)
  are per-mesh baked atlases with their own UV layout, not tileable surfaces. Only the four sets above tile. So the "CARLA facades" of this
  preset are a plain wall and a brick; windows are still our own drawing.
- **Channel order.** Every PNG of the package has red and blue swapped (H3-15 measurement, see "Channel order" below), so all four sets are swapped back,
  colour, normal and ORM. Normal maps are Unreal's DirectX style and the green channel is flipped.
- The preset only swaps materials; geometry, tags, palettes and alignment are identical to `cc0`.

## Images (target/tmp/city/, not versioned)

Rendered with `ci/render-city.sh`: Godot 4.7.2 compatibility renderer under `xvfb-run` on llvmpipe (no GPU), 1280x720, our own sun,
sky, fog and a plain ground plane. Frame time is not meaningful. See the report for the list of files and what they show.

## Recommendation

**Use OSM2World as the offline generator for the city layer**, keep our own extruder as the fallback.

- Why: it already solves what is expensive to do well (multipolygons, building parts, `building:levels`, roofs, walls with windows,
  trees, kerbs, UVs and normals), emits a standard glb, and its alignment with our frame is exact once the vertices go through geodetic
  coordinates (measured above). With a style config, per-building tags and one drawn texture the look moves from "default OSM2World" to
  something plausible for the Eixample in about two days of work, and it is deterministic (below).
- Cost and risks: a JVM is needed only on the machine that builds the city (not in the game); the project has no tagged releases
  and the pinned zip may disappear (mitigate: keep a copy of the zip next to the data, `ci/fetch-osm2world.sh` verifies it); LOD
  matters (637 MB at LOD 4 against 18 MB at LOD 2); buildings carry no OSM id in the glb (an `exportMetadata` option exists, not tried);
  facade detail stays generic (no real shopfronts, no per-building photos); the glb has about 1 100 materials, one per colour, which a
  Godot importer turns into 1 100 `StandardMaterial3D`; bake or share them when the node is built (vertex colour on a few materials would do).
- **Own extruder (fallback), effort estimate:** footprints from OSM, height `height` or `building:levels * 3 m`, flat roof, one material per
  building class, no windows geometry (a facade shader or window texture by UV), `earcut` triangulation, 3-5 days in Rust, more for
  multipolygon holes, parts and roofs; it would drop the JVM and could live in a `apps/` tool. Worth it only if the JVM or OSM2World's
  maintenance becomes a problem.

Determinism: two independent OSM2World runs differ only in node, material and image order (thread timing: same multiset of vertices,
materials and colours). `city_frame.py` sorts them, and the two final glb files are **byte-identical** (SHA-256 `1672f433...f5c2`
for `cc0`); `osm_prep.py` and the frame step are also byte-identical on repetition.

## Godot node (H3-15)

`apps/godot-project/city_visuals.gd`, presentation only. Nothing in the simulation, server, CLI or MCP knows it exists.

- **Finding it.** Only when a file exists: `CARSYM_CITY_GLB`, `-- --city=PATH`, `$CARSYM_DATA_DIR/city/<map>-<preset>.glb`, then (Eixample only)
  `data/raw/city/out/<preset>/city-<preset>.game.glb` (or the unpacked `city-<preset>.glb`). The menu row "Edificios de OSM (experimental)"
  (Desactivado / Estilo CC0 / Estilo CARLA (local)) shows only for a map that has a city that lines up, and only the presets on disk.
- **Packing (`city_pack.py`, step 6 of `ci/build-city.sh`).** Drops OSM2World roads, junctions, markings and cobbles (sidewalk paving stays as
  `ground`), moves each material's tint into the vertex colours and merges per (128 m cell, kind): the 4 364 nodes and 924 materials become
  108 meshes and 19 materials. Godot reads vertex colours as sRGB (measured: linear 0.533 came out as 0.25, and `vertex_color_is_srgb` changed
  nothing in the compatibility renderer), so the packed `COLOR_0` is sRGB-encoded (`carsym_city.vertex_colour_encoding`); other viewers show it lighter.
  An unpacked glb also loads (roads dropped by name and material) but is slow.
- **Frame check.** The converter records `scenes[0].extras.carsym_frame.projection_origin_lat_lon`; the node compares it with the `geoReference` of
  the map's `map.xodr` (read from the `.carsymmap`, tolerance 2e-6 degrees, about 0.2 m). A different origin, an unreadable file or a map with no
  origin is refused: log warning only, the drive goes on without the city, nothing on screen. Tested headless (`tests/city_smoke.gd`).
- **Loading.** `GLTFDocument` runs on a worker thread (a RefCounted `Worker`, never a node method); the main thread hangs the meshes in the scene
  within the frame budget behind the existing loading screen (Cancel/Esc, timeout fallback, progress that never goes down, simulation not stepped).
  Cancelling does not wait for the thread: it is joined later by `reap`. A drive with the city records the same bytes as one without.
- **Ground.** The city has its own sidewalks; a plain ground lies 10 cm under the simulation ground, which is hidden, and the road mesh is drawn 5 cm lower
  (as the art loader does, drawing only). Buildings cast shadows; props are not shadowed and are culled beyond 260 m. No collision.
- **Credits.** ODbL credit, OSM2World, the textures of the style and, for `local-carla`, the CARLA texture note: in the log and on the credits screen
  (`credits.gd` is the single source), never on the HUD or the loading screen.
- **Distribution.** The glb is never bundled: `ci/check-assets-manifest.py` fails on a `*.carsymcity` outside `data/raw/`, a `city-*.glb` in the Godot
  project, and any export preset or `package-linux.sh` line naming one; the preset must exclude `*.carsymcity` and `city-*.glb`.

### Measurements (llvmpipe, 1280x720, `tests/city_shot.gd`; a proxy, the owner has an RX 580)

| | unpacked glb (loader drops roads) | packed, cell 128 m |
|---|---|---|
| meshes / surfaces in the scene | 3 217 / 3 217 | 108 / 452 (cc0), 107 / 246 (local-carla) |
| materials | 915 | 19 (cc0), 12 (local-carla) |
| load until ready | 9.9 s (parse 5.1 s + scene 2.8 s) | 0.35-1.1 s (parse 0.2-1.0 s) |
| draw calls, street / aerial / whole city | 1 582 / 2 056 / 3 018 | 346 / 375 / 292 (cc0); 155 / 170 / 143 (local-carla) |
| frame time, street / aerial | 110 / 126 ms | 93 / 109 ms (cc0), 90 / 108 ms (local-carla) |
| texture memory / static memory | 66 MiB / 89 MiB | 56 MiB (cc0), 37 MiB (local-carla) / 45 MiB |

Draw calls include the shadow pass. Cells of 256 m give 291 / 246 draws but more primitives (no culling) and slower frames (111 / 119 ms), so 128 m stays.
Trees (710) are merged per cell rather than instanced: they have 12 vertices each, so a MultiMesh would not beat the merge. First frames on llvmpipe
are slow (shader and texture upload), unrelated to the loader. Frame times here are fill-rate bound and say little about the GPU.

### Channel order (the open note of H3-14)

**Every PNG of a `.carsymart` has red and blue swapped.** Evidence on `town05.carsymart`: the 120 normal maps average R 244, G 127, B 133 (a tangent
normal is violet, B near 255); the 119 ORM maps average R 60, G 160, B 227 (median AO 0, metallic 238, implausible; swapped: AO 238, metallic 0); 64 of
141 colour textures are blue-dominant and 11 warm. `target/tmp/channels/raw-top_swapped-bottom.png` (not versioned) shows brick, asphalt, sidewalk, wall,
normal and ORM raw above and swapped below: blue brick becomes red brick, the pink normal map becomes violet. Grey textures (asphalt, wall) do not change.
Fixes: the Town05 loader swaps after the shrink (`art_loader.gd`, about 6 ms per 256 px texture and 90 ms per 1 024 px one; `CARSYM_ART_SWAP_RB=0`
disables it) and the `local-carla` preset swaps colour, normal and ORM of all four sets (`textures.py`). The right fix is in the extractor
(`apps/carla-art`, owned by H3-10), after which the swap should be turned off. The H3-14 guess (only brick and sidewalk) was incomplete.

## Images (H3-15, `target/tmp/city-game/`, not versioned)

`<preset>-street|street2|aerial|city|roof|chase.png`, Eixample, llvmpipe. Honest description: the cc0 street view shows tall tinted facades with balcony
windows, plane trees, beige paving on the sidewalks and the grey simulation road; the aerial view shows the 480 m zone of blocks and the plain grey
ground beyond it (the city ends at the cut). `local-carla` has dark red-brown brick (correct after the swap), grey roofs, light grey sidewalks (its
sidewalk texture is not visible) and the same trees. Trees are very saturated green, the car is the placeholder box, there is no sky detail.

## Open points and risks

- Owner visual check on a real GPU (everything here is llvmpipe, one frame takes seconds).
- Only a 480 x 470 m zone was built; the whole map needs OSM2World tiling (`tileset` command, 3D Tiles) or several runs.
- Merged (see the measurements); draw calls on a real GPU are unmeasured.
- Owner visual and frame-time check of the Godot node on the RX 580 is pending.
- The disk was saturated by other work during this spike, so the working copies lived in `/dev/shm` (`CITY_DIR`, `OSM2WORLD_DIR`);
  the scripts default to `data/raw/` and take those variables.
- `align_check.py` loads only closed ways as building outlines; multipolygon courtyards are not treated, hence the tail of check A.
