# CARLA map import (H3)

How the CARLA `Town05` OpenDRIVE file is obtained for the H3 conversion. Licence status: `docs/DATA_LICENSES.md`, section 6 (CARLA code is MIT, CARLA-specific assets are CC-BY, and the project owner holds a written authorization from the CARLA project team, CVC/UAB; vehicle brand names and Unreal Engine content are third party and are not redistributed).

## Fetching

```sh
ci/fetch-carla-map.sh        # writes data/raw/carla/Town05.xodr (gitignored via /data/raw/)
```

The script is idempotent (no download when the pinned hash already matches), uses strict bash, downloads over HTTPS only, and refuses any file whose size or SHA-256 differs from the pinned values.

| Item | Value |
|---|---|
| Source | `carla-simulator/scenario_runner`, commit `68842007976396e862268563ef4bfefaa229dab9`, path `srunner/scenic/assets/Town05.xodr` (MIT, CVC/UAB) |
| Size | 4 651 162 bytes |
| SHA-256 | `7edc53b0be840e177598da7a4ed9571146d7b2595ce280d154c90f92e8a48851` |
| Header | OpenDRIVE 1.4, exported 2020-07-29 with RoadRunner 2019.2.12 |
| Content | 323 roads, 21 junctions, 486 driving lanes, 59 signals, 138 objects, no `poly3`/`paramPoly3` |

## Version caveat (read first)

The release pinned for H3 is CARLA 0.9.15, content id `20231108_c5101a5` (last line of `Util/ContentVersions.txt`). The exact 0.9.15 `Town05.xodr` is only inside the content tarball, which is about 21.5 GB of sequential gzip (`http://carla-assets.s3.amazonaws.com/20231108_c5101a5.tar.gz` answers 403; the Backblaze mirror `https://carla-assets.s3.us-east-005.backblazeb2.com/20231108_c5101a5.tar.gz` serves ranges but gzip cannot be indexed, so the file cannot be extracted without reading an unknown share of the whole archive). The CARLA repository at tag 0.9.15 ships no town `.xodr` (only `PythonAPI/util/opendrive/TownBig.xodr` and a template), and no CARLA server is installed here.

The fetched file is therefore the official CARLA-org copy above, **not verified identical to the 0.9.15 content**. Another official copy, `carla-simulator/opendrive-test-files` (commit `5929b67`, MIT, 2019), is older (RoadRunner 2019.0, 259 roads) and is not used. If the exact 0.9.15 file is needed, export it from a 0.9.15 server with `client.get_world().get_map().to_opendrive()` (or extract `CarlaUE4/Content/Carla/Maps/OpenDrive/Town05.xodr` from the content) and compare with the hash above; any difference should be recorded here before changing the pin.

## Importer probe (H3-2)

Run on 2026-12-11 against the pinned file with a throwaway harness outside the repository, calling `sim-api` with the map-size limits raised:

- `simctl map validate data/raw/carla/Town05.xodr` fails with `limit_exceeded`: the file (4.65 MB) exceeds the 4 MiB (`4194304`) limit for `map.xodr` in `sim-api`/`sim-assets` (`max_map_bytes`).
- With the limit raised, `validate_map`, `get_map_info` and `create_world` all succeed: 323 roads, 21 junctions, 486 driving lanes, 345 surface patches, 51 720 vertices, 78 249 triangles (limit 500 000), no unfilled junctions. The importer reports no `Unsupported` or other parse error on this file.
- The only blocker found is therefore size. Whitespace removal alone gives about 3.75 MB (under the limit); also rounding floats to 4 decimals gives about 2.25 MB. Both are feasible inside a converter without touching geometry semantics.
- Ignored but present: 211 `<signals>` blocks, 87 `<objects>` blocks, 1 714 `userData`, 323 `lateralProfile` (superelevation is parsed).

## Conversion to a `.carsymmap` (H3-3, H3-4)

```sh
ci/make-town05.sh     # fetch (idempotent), convert to assets/maps/town05/town05.carsymmap, validate
# or: cargo run --release -p carla2carsymmap -- data/raw/carla/Town05.xodr \
#       --pack town05.carsymmap --id town05 --version 1.1.0 --spawns 16 [--out min.xodr] [--digits N|none] [--no-objects]
```

`carla2carsymmap` (`apps/carla2carsymmap`) is an offline tool like `osm2xodr`: it reads one file, never uses the network, and no game or core crate depends on it. Packaging is `sim_assets::Package::build_with_objects` (the manifest has the same fields `osm2xodr::pack::pack_with_spawns` writes for the OSM maps); the tool adds the minifier, the spawn points, the signals and objects (H3-8) and the CARLA `LICENSES` text. The same input and options always give the same bytes (checked: two runs, one SHA-256).

**Limits (H3-3).** The `max_map_bytes` limit rose from 4 MiB to 16 MiB and the package limit from 8 to 32 MiB, in `sim-assets` and in the `sim-api` defaults (so CLI, MCP and the game agree); the reasoning, including why `schema_version` does not change, is in `docs/MAP_FORMAT.md`. The importer needed no change for Town05: the probe above found no `Unsupported` error, and no fixture was added for importer gaps because there are none.

**Minifier.** It rewrites the XML without whitespace between elements, comments or processing instructions, and rounds numeric attributes (not ids, names or references) to **10 significant digits**, printed in the shortest plain form. Size: 4 651 162 bytes become 3 748 106 with whitespace alone and 2 389 565 with rounding; the package was 2 396 672 bytes (2.4 MB, under the ~3 MB the repository is willing to commit without a separate justification). Since H3-8 the minifier also drops authoring data (see below) and the package is 2 010 112 bytes (minified map 1 893 052 bytes plus 108 708 bytes of `map.objects.json`).

Why significant digits and not decimals (measured on Town05, equivalence against the whitespace-only file):

| Rounding | Imports | Surface vertices (reference 51 720) | Largest height difference |
|---|---|---|---|
| 4 decimals | no: road 19, reference line discontinuous at s = 69.87 | n/a | n/a |
| 5 decimals | no: road 37, step in the elevation profile | n/a | n/a |
| 6 decimals | yes | 54 394 (+5.2 %) | not measured |
| 6 significant digits | yes | 55 718 (+7.7 %) | 2.0 mm |
| 9 significant digits | yes | 51 772 (+0.1 %) | 0.4 mm |
| **10 significant digits** | yes | **51 712 (-0.02 %)** | **0.0 mm** |

The elevation coefficients (`b`, `c`, `d`) are tiny and multiplied by `s` cubed, so fixed decimals corrupt the surface. Equality of the vertex count is not a property of any rounding (even 12 digits gives 51 710: the tessellation adds or drops a few vertices where a chord error sits at its threshold), so the test (`apps/carla2carsymmap/tests`) requires identical roads, junctions, lanes and lane links, total lane length within 1 cm, surface extents within 1 mm and mesh size within 0.1 %, and also asserts that 6 digits fail that check. Result on Town05: 323 roads, 21 junctions, 486 lanes, 23 946.065 m of lane, identical.

**Package.** `id` `town05`, `version` `1.0.0`, `schema_version` 2, licence `MIT AND CC-BY-4.0`, attribution `CARLA Simulator, CVC/UAB, https://carla.org`; `source_commit` records the SHA-256 of the input; `LICENSES` states the CARLA licences, that written authorization from the CARLA project team exists (it is not quoted), and the changes. 16 spawn points (`spawn-1`..`spawn-16`) at the middle of driving lanes of ordinary roads (not inside a junction) at least 40 m long and with a successor, spread evenly in lane-id order. No barriers or obstacles: the format does not need them and CARLA's guard rails are not in the OpenDRIVE file. Attribution file: `assets/maps/town05/ATTRIBUTION.md`.

**Checked with `simctl`:** `map validate` (valid, bounds x -318.9..220.9, y -218.9..217.8, z -0.05..10.03), `map install` into an empty `CARSYM_DATA_DIR`, `map list` shows `town05` with its 16 spawn points. Traffic on it: `docs/TRAFFIC_MODEL.md` and `docs/TEST_REPORT.md`.

**Not done.** The owner has not seen this map in Godot. Signals and objects of the file are ignored by the importer; traffic lights are synthetic. 32 of 486 lanes (6.6 %) are outside the largest strongly connected component of the lane graph. The source copy is not verified identical to CARLA 0.9.15 (see the version caveat).


## Content inventory and extraction feasibility (H3-7)

Inventory of the pinned content tarball (`20231108_c5101a5`, 21 562 285 126 bytes, SHA-256 `9287d628...eecba8b`): `docs/CARLA_CONTENT_INVENTORY.md` (counts and sizes; the per-file list is 10.7 MB, 2.2 MB gzipped, and stays local in `data/raw/carla-content/inventory.json`, regenerated by `carla-inventory`, see that file). Streaming the tarball once takes about 10 minutes on this machine (gzip is sequential and the disk is the limit); the tool pipes the tarball through the system `gzip -dc` (Linux only; no new crate, so the dependency firewall and its allowlist are untouched), reads the tar stream with a small built-in reader, hashes every file as it is read and never extracts anything. Everything below is an observation about this tarball, not a legal finding.

**What is in it.** 43 337 regular files, 25.1 GB uncompressed: 42 858 `.uasset`, 324 `.umap`, 20 `.xodr` (including the exact 0.9.15 `Town05.xodr` in `Maps/OpenDrive/`), 26 `.fbx`, 1 `.obj`, a few PNG/TGA, 7 `.pcd` point clouds (1.5 GB, `HDMaps`). There is no `.uexp`, no `.ubulk` and no audio or font file. Static content is about 20 GB: textures about 13 GB, meshes about 4 GB.

**Licence file in the tarball.** The root `LICENSE` (251 bytes) is a generic Creative Commons Attribution 4.0 notice for the whole content; it names no exceptions, which is consistent with, not a substitute for, the written statements that third-party content keeps its own licence.

**Third-party signals.** The path heuristics found nothing named after a marketplace, Megascans/Quixel, Synty, "UE-Only", a font or audio. The only hint that fires is `vehicle_brand` (1 210 files under vehicle folders whose names contain a maker). The absence of hints says only that paths were cleaned, not that origin is known: CARLA confirmed there is no inventory of origins. Provenance has to come from the packages themselves (for example `AssetImportData` source paths, see below) and from review.

### Format findings

The assets are **uncooked editor packages**, not cooked ones: legacy header with the editor tag, `FileVersionUE4` 518 or 522 depending on the file (saved by different editor builds), tagged properties with editor-only data (`AssetImportData`, `BuildSettings`, `SourceModels`), everything inline in one `.uasset` (that is why there are no `.uexp`/`.ubulk`). Consequences, checked on samples extracted to `target/tmp` only (a prop mesh, a building mesh, a bush mesh, a texture, a material, one `.fbx`):

| Item | Finding |
|---|---|
| Textures (`UTexture2D`) | The editor **source** is embedded: the sample (256x256 RGBA) holds a complete PNG (`bPNGCompressed`), found and decoded with Pillow. No cooked mip chain, so CUE4Parse reports `PF_Unknown`, 0x0, no mips and cannot decode it. A small reader of the source bulk data is enough. |
| Static meshes (`UStaticMesh`) | `RenderData` is **absent** (it is built by the editor, not saved). The geometry is in `SourceModels` as a zlib-compressed bulk block (80 130 bytes inflated from 21 715 for the trash can), which is the editor's mesh description, not a vertex/index buffer. Positions, UVs and normals are present and are now read by an own parser (stage 2 spike, last section); no open tool was found that parses it. |
| Materials (`UMaterial`, `MI_*`) | The expression graph is readable (CUE4Parse lists `MaterialExpressionTextureSample` nodes and parameters), so base colour, normal and ORM texture references can be recovered; the shader itself is not portable and would be re-authored as PBR constants plus textures. |
| `.xodr` | Plain text; `Maps/OpenDrive/Town05.xodr` is **byte-identical** to the ScenarioRunner copy pinned above (same SHA-256 `7edc53b0...`, checked 2026-12-12), which closes the version caveat: that file is the 0.9.15 one. |
| `.fbx`/`.obj` | Only 27 files (Houdini building pieces); trivially readable by any glTF converter. |

### Tools (primary sources: project pages and package registries, 2026-12-12)

| Tool | Language | Licence | Notes |
|---|---|---|---|
| CUE4Parse (<https://github.com/FabianFG/CUE4Parse>, NuGet `CUE4Parse`, `CUE4Parse-Conversion`) | C# | Apache-2.0 | UE4 and UE5; has `UStaticMesh`, `UTexture2D`, `UMaterial`. Opened all 5 sample packages and listed exports with class names at `GAME_UE4_26`. Targets cooked data: meshes and textures come out empty here (see above). The best choice for **cooked** CARLA (see design). |
| UAssetAPI (<https://github.com/atenfyr/UAssetAPI>) | C# | MIT | Low-level read/write of cooked and uncooked `.uasset`, about 4.13 to 5.7. Gives raw exports and properties; no mesh or texture decoding. Good for reading the editor bulk data by hand. |
| `unreal_asset` (crates.io 0.1.16, <https://github.com/AstroTechies/unrealmodding>) | Rust | MIT | The only Rust route. Its export modules are data table, class, enum, function, level, normal, property, string table, struct, raw; no static mesh, texture or material export. Crate last published 2023-07; no UE4.26-specific guarantee found. |
| FModel (<https://github.com/4sval/FModel>) | C# GUI | GPL-3.0 | Front end over CUE4Parse; GPL means it must not be linked or copied into the project. Not needed. |

**Rust-only route.** It exists only in part: `unreal_asset` can parse the package tables and tagged properties and hand back raw export bytes, and the rest (PNG source, zlib block, mesh description) is plain zlib and PNG, doable with `flate2`/`png` in an offline converter app. The core must not depend on any of this. An offline converter app (like `carla2carsymmap`) outside the core crates is consistent with `AGENTS.md`; using a C# tool for exploration or as an oracle is acceptable, linking it into the shipped product is not.

### H3-8: signals and objects (built) and the H3-9 design (stage 1 built, see the last section)

**H3-8, data from the `.xodr`** (built; results in the next section; this is the design as it was proposed). `Maps/OpenDrive/Town05.xodr` has 59 `<signal>` and 138 `<object>` elements (in 211 `<signals>` and 87 `<objects>` blocks). Extend `sim-map` to parse `signal`, `signalReference` and `object` (position by road s/t, type, name, orientation, heading, `userData`), keep them in the map model, and put them into the package as a new optional `map.objects.json` (declared in the manifest), without a `schema_version` bump while old readers ignore it. Real signals replace the synthetic traffic lights only where a controller/signal exists; the rest stays synthetic and labelled so. Risk: low; the `.xodr` is CARLA-authored data, but `userData` strings can name Unreal assets, which must not leak third-party names into the package.

**H3-9, art extractor** (about 1-2 weeks; two stages):

1. *Textures and materials first (small risk, high value).* `apps/carla-art` (offline, no game dependency): read the package tables, extract the embedded PNG/raw source of each `T_*`, read each material's texture references and constants, and write KTX2/PNG plus a small JSON material. Scope by map: Town05 names 1 532 files (534 MB), so a first target is a few hundred meshes and about 1 GB of textures. Resize to a budget (for example 1024 px) and use WebP/KTX2 so a map stays under about 100 MB.
2. *Meshes.* Two options with a real fork:
   - **A. Parse the uncooked mesh description** from `SourceModels` (own parser, working from the sample bytes; format knowledge comes from the engine's documented serialization, so this needs a careful clean-room pass and a fuzzed reader). Risk: medium-high (undocumented format, several versions 518/522), cost about 1 week for static meshes.
   - **B. Use the cooked CARLA 0.9.15 release** (<https://carla-releases.s3.us-east-005.backblazeb2.com/Linux/CARLA_0.9.15.tar.gz>, 8 386 636 048 bytes by HTTP HEAD; not downloaded) whose pak holds cooked `.uasset/.uexp/.ubulk` with `RenderData`; CUE4Parse reads that and CUE4Parse-Conversion writes glTF/PSK. Risk: low for parsing, but a second 8.4 GB download, a C# oracle or converter run outside the core, and unverified that its content equals this tarball. Recommended to verify first with one pak file.
   Recommendation: try B on three samples before committing to A; keep A as fallback. Vehicles last (1 663 files, 1.98 GB, maker names in 1 210 paths).

**Output format.** Meshes to glTF 2.0 (`.glb`) with external texture references, one file per asset plus a placement list from the `.umap` (Town05.umap is 43 MB) or from the OpenDRIVE objects. Textures as KTX2 or PNG.

**Format change.** Do not put art in the `.carsymmap` map package (it carries road data under a 32 MiB limit and is installed everywhere). Add a separate **art package** type, for example `.carsymart` (same zip layout: `manifest.json`, `LICENSES`, `ATTRIBUTION`, `glb/`, `textures/`, `placements.json`), referenced from the map manifest by id and version, optional at load time so the server and CLI keep working without it (D01-D12: the simulation never needs it; Godot only presents it). Each art package gets its own manifest record `pending_verification` and `ships_in_distribution: false` until reviewed, and the checker already blocks distributing it.

**Provenance to keep per asset:** source path in the tarball, SHA-256, the `AssetImportData` source file name when present (it often names the original DCC file and sometimes the author), and the inventory hints. A reviewer works from this list.

**Open points.** The exact status of the 7 `.pcd` point clouds and `HoudiniEngine` pieces is unknown; fonts and audio are absent; no tool here can verify whether a given mesh is CARLA-made.

## Signals and objects in the package (H3-8, built)

What changed, with the proposal above as the base:

- **`sim-map`** (`objects.rs`): `read_objects` reads `<signal>`, `<signalReference>`, root `<controller>` and `<object>` into `MapObjects` (neutral data, bounded, typed errors, stable order, generated ids). It is opt-in: `LaneGraph::from_xodr` does not read them; `LaneGraph::with_objects` attaches and validates them. The fields, the allow-list and the limits are in `docs/MAP_FORMAT.md`.
- **Package** (`sim-assets`): optional fourth entry `map.objects.json`, declared in `files`; no `schema_version` bump. An old reader rejects such a package with a clear error (`package entry map.objects.json is not part of a map package`), because it demands exactly three entries and two `files`; it cannot ignore the entry, so the "old readers ignore it" idea of the proposal does not hold for readers that are already published. Packages without objects are byte-identical to before.
- **Converter**: reads the objects from the original file (the minifier drops the `userData` that holds the turn relation), writes them to the package, and now **drops authoring data from the packaged `.xodr`**: every `userData` element and the `name`/`text` of signals, objects and controllers. This is the licence safeguard of the proposal ("`userData` strings can name Unreal assets"): before this change the packaged map still carried `Sign_Stop`, `Signal_3Light_Post01`, RoadRunner scene and lane GUIDs. Roads and lanes keep their `name`. `--no-objects` leaves the objects out.
- **Traffic** (`sim-traffic`): where a map controller governs an incoming lane of a junction, that lane's signal head takes the controller's phase (`sequence` rank among the junction's controllers) and is labelled `plan_source: "map"`; the other lanes of the junction, and junctions without controllers, stay synthetic and labelled so. Durations are always assumed (OpenDRIVE has no cycle times). A controller governs the road its signals stand on and every road with a `signalReference` to them: on a connecting road, the lanes that lead into it; on an ordinary road, the lanes that run the way the signal faces and end at a junction. `SignalConfig::map_signals` (default on) turns this off.
- **API**: `get_map_info`/`validate_map` for a package report `summary.objects` (counts) when the package has them. The objects themselves are not exposed through the API, CLI or MCP.

**Town05 numbers** (pinned file, `town05` 1.1.0): 59 signals (54 traffic lights, all dynamic and in a controller; 5 stop signs), 211 signal references (106 straight, 54 right, 51 left; all point to a dynamic signal or a stop sign), 53 controllers (52 with one signal, 1 with two; `sequence` 0 to 3), 138 objects (66 crosswalks, 57 road markings, 10 stop lines, 5 sign posts). `map.objects.json` is 108 708 bytes; the package is byte-identical in two runs (`436227c5`). The signals stand on connecting roads (54 of 59); the references are all on connecting roads.

**Traffic before and after** (`apps/carla2carsymmap/tests/traffic.rs`, seed 7, 20 000 ticks, signals seed 3; the run is deterministic, so debug and release give the same figures): 21 junctions get 150 heads; synthetic only: all 150 synthetic, two phases, cycle 50 s; with the map: 111 heads from the map in 15 junctions and 39 synthetic (6 junctions have no controller), up to 4 phases (cycle 100 s).

| Vehicles | Signals | Longest stop | Mean speed | Despawned |
|---|---|---|---|---|
| 100 | synthetic | 41.9 s | 5.34 m/s | 0 |
| 100 | from the map | 73.3 s | 4.18 m/s | 0 |
| 200 | synthetic | 81.0 s | 4.48 m/s | 0 |
| 200 | from the map | 73.7 s | 3.92 m/s | 0 |

Both pass the same criteria (stop under 150 s, mean over 2 m/s). Traffic is slower with the map because junctions with four controllers give each approach a quarter of the cycle instead of half; that is what the map says, with assumed durations.

**Limits and open points.** The phases are an order, not a plan: no green times exist in the data. The `signalReference` `turnRelation` is stored but traffic does not use it (all connecting roads of an approach share its controller's phase). Signals of unknown kind, `validity` lane ranges and `<junction><controller>` entries are not read. The packaged `.xodr` still has road, junction and lane names. The H3-9 art design above is unchanged.

## Art extractor, stage 1: textures and materials (H3-9, built)

`apps/carla-art` implements stage 1 of the design above (format and rules: `docs/ART_PACKAGE.md`). It is an offline converter outside the core: it adds no external crate (the allowlist of `tests/architecture` is unchanged), streams the tarball **once** with the `carla-inventory` tar reader behind the system `gzip -dc`, and writes `data/raw/carla-content/art/town05.carsymart` plus a local id mapping. Two readers are its own, because no compression, image or Unreal crate is allowed: zlib/DEFLATE with an output limit, and the tables and tagged properties of the editor packages. The sources of the format knowledge are the packages themselves (checked on samples) and the public descriptions of the Unreal package layout; CUE4Parse was not used (it cannot read uncooked textures, see above) and no GPL code is linked.

**Findings that changed the design.** (1) A texture's source PNG is not always next to its export: it is either raw right after the exports or inside Unreal's chunked zlib container (tag, chunk size, totals, a size table, one zlib stream per chunk); both are read. (2) The `bPNGCompressed` flag is omitted when false, so only an explicit `true` means a PNG source; 138 of the 4 069 non-denied textures have a raw (for example 16-bit) source and are skipped. (3) Some structs (material inputs) have their own binary form; they are skipped by size so one of them does not lose a whole material. (4) CARLA materials are almost all instances of a few master materials, whose texture, scalar and vector parameters are enough; the expression graph is not evaluated. (5) Meshes carry only the materials they use; the placement of Town05's meshes is in the imports of its sublevels (`Maps/Sublevels/Town05_Opt/*.umap`), so the closure of the map is those imports plus the packages named after the map.

**Result on the pinned tarball** (run twice, byte-identical):

| | |
|---|---|
| Tarball SHA-256 | `9287d628...eecba8b` (the pinned one, computed on the stream) |
| Entries / packages read / unparsed | 44 711 / 40 036 / 0 |
| Static mesh headers read (geometry never read) | 32 760 |
| Levels of the map read | 11 |
| Materials / material instances read | 846 / 1 524 |
| Textures seen (not denied) / skipped, source not PNG | 4 069 / 138 |
| Excluded by the deny-list, by reason | vehicle folders 2 545; `plates` 136, `plate` 7; `banner` 66; `billboard` 28; `advert` 13; `poster` 10; `logo` 10; `carlacola` 11; `c3` 5; `micro` 2 (2 833 packages) |
| Closure of Town05 | 1 679 seed packages (1 640 are meshes), 163 material packages referenced (1 not in the tarball, 2 denied, 12 parents folded), 333 texture references (303 distinct images; 2 engine textures and 33 bindings with no slot not carried) |
| Package | 160 materials (144 with textures, 16 constants only; 14 masked, 13 two-sided), 303 textures, 420 730 119 bytes of PNG, 421 128 704 bytes in all, SHA-256 `586c226c...a429e89` |
| Texture slots | base colour 140, normal 132, packed ORM 127, opacity 2, emissive 1; colour factor on 90 materials, roughness on 3, metallic on 1 |
| Image sizes | 1024 px 119, 512 px 105, 2048 px 48, smaller 31 |
| Time | 36.5 min wall, 814 s user (two extractions running at once on the same disk) |

All 303 PNG files decode with Pillow, and their sizes equal the ones in `materials.json`. No source name, authoring path or `Static/` path is inside the package (a test and a search of the real one).

**Deviations from the design.** Textures are not resized or converted to KTX2 or WebP: no image library is allowed and writing an encoder was out of scope, so the package is 421 MB, not under 100 MB. The Town05 set is the closure of its levels, not "a few hundred meshes": materials are not shared per mesh but per package, so the 160 materials cover 1 640 meshes. Vehicles are excluded entirely (stage 3 of the order of work), as are textures of any package whose path carries a maker, model, logo or plate word; the list over-excludes on purpose.

**Open points.** The `micro` and `c3` exclusions are brand words used as plain words (a skin texture, a building code); a reviewer may want them back. 16 materials have no texture (constants only). The deny-list is on names: a texture whose pixels show a logo under a harmless name is not detectable here and is why the package stays `pending_verification`. Stage 2 (meshes) is built, see the next sections.

## Art extractor, stage 2 spike: static mesh geometry (H3-9, spike done)

**Question.** Can the geometry of the uncooked static meshes of the pinned tarball be recovered with an own, clean-room parser (option A), or does stage 2 need the cooked 0.9.15 release (option B, 8.4 GB, not downloaded)?

**Answer: option A is viable.** `apps/carla-art/src/mesh.rs` (`carla-art probe-mesh <mesh.uasset> [--obj out.obj]`) reads the positions, the three UV sets, the normals, the triangles, the polygon groups and the slot name of each group, and maps the slots to the materials of the mesh through `StaticMaterials`. The layout is in `docs/ART_PACKAGE.md`, section "Mesh source layout". One correction to the stage 1 note: the leading `520` of the inflated block is the vertex count of the sample, not a version; the block is a sequence of element containers, attribute sets and triangles, not a versioned FRawMesh.

**Samples** (extracted from the tarball by an early-exit scan to `data/raw/carla-content/samples/`, git-ignored; vehicles and brand items not touched, and `probe-mesh` applies the deny-list to the file name):

| Sample | Vertices | Instances | Triangles | Slots | Bounding box in metres (X, Y, Z) | Area m2 | Volume m3 |
|---|---|---|---|---|---|---|---|
| trash can (`SM_TrashCan01`) | 118 | 576 | 192 | 1 | -0.32..0.32, -0.28..0.28, 0..0.85 | 1.82 | 0.115 |
| bush (`SM_oldBush_01`) | 27 | 96 | 32 | 1 | -0.20..0.20, -0.20..0.20, 0..0.48 | 0.76 | 0 (open) |
| house (`SM_House03`) | 523 | 2 916 | 972 | 4 | -9.12..8.09, -6.89..9.03, -0.07..8.78 | 886.6 | 1 358 |
| terraced house (`SM_TerracedHouse02_1`) | 480 | 2 547 | 849 | 7 | -4.93..4.93, -4.47..4.48, 0..7.39 | 466.4 | 409.5 |
| building (`SM_buildingTown05_Opt_1slot`, in Town05) | 520 | 2 340 | 780 | 1 | -24.4..23.7, -17.2..19.0, -15.0..73.1 | 11 816 | 3 765 |

**Checks** (all five): every instance, vertex, polygon and group index is in range, no non-finite position, no unused vertex, unit normals (the terraced house has two degenerate triangles with zero normals), UVs inside 0..1 except a tiling range on two meshes, sizes plausible in metres (a 0.85 m bin, a 7.4 m terrace house; Z from 0, up), the polygon groups of the houses use every slot (7 of 7, 4 of 4) with names that match `StaticMaterials` one to one, the signed volume is positive after the frame conversion (negative before, which fixes the handedness), and the area and volume of the houses are of a house. A quick look of the OBJ written to `target/tmp` (front and top views drawn with matplotlib) shows a recognisable bin with lid and handles, a house with its roof and a terrace facade with windows, door and cornice. Not done: rendering in Blender or Godot, and a comparison against an independent reader (none exists for uncooked data).

**Cost of the full extraction** (not started): about 3-4 days. The reader exists; what is left is a mesh section in the `.carsymart` format (positions, indices, UV sets and normals per mesh and one slot table per mesh pointing to the stage 1 material ids; quantisation to keep 1 640 meshes small), the closure of the map reusing the stage 1 pass (meshes are spilled like textures, they are small: 100-200 kB each), the run over the tarball (one pass, 20-40 min) and a verification that checks every mesh. Meshes under `Static/Building/00_Opt/Bridge/SM_MERGED_*` are 768-782 bytes and carry no source (typed `NoSource`); they and other geometry that is not a static mesh (HLOD, instanced foliage) will be counted in the report.

**Risks.** (1) Five samples is little: a mesh with polygons of more than three sides, an attribute type not seen, or a source model of another editor version is untested and would be a typed error, not a silent loss. (2) Meshes with several source models are read (LODs) but only the first is meant for the package. (3) Some meshes (leaf cards, foliage) are open surfaces, so volume is not a general check; the checks above are per-index validity and bounding boxes. (4) The editor geometry is the source before the engine's own processing (no lightmap UVs, no tangents are carried): enough for a presentation layer, which computes them. (5) The deny-list works on package names; a mesh whose shape is a logo under a harmless name is not detectable, as for textures.

## Art extractor, stage 2: static meshes (H3-9, built)

`carla-art extract` now also packs the geometry of every static mesh of the Town05 closure into the same `.carsymart` (format version 2: `meshes.json` with a slot table per mesh, `meshes/gNNNN.msh` blobs; layout and rules in `docs/ART_PACKAGE.md`, "Meshes" and "Mesh blobs"). The reader of the spike (`mesh.rs`) is the source; `meshpack.rs` encodes level of detail 0 (positions, normals as snorm16, UV0, indices grouped by slot) in the project frame and decodes it strictly. The pass is still **one** pass over the tarball: the 11 levels of Town05 come before the meshes in the tarball, so a mesh is read only when its path names the map or a level already listed it (1 640 of 32 760), and `--all-meshes` reads every non-denied mesh if that ever stops being true (a level after the mesh it places is a typed error, never a silent loss).

**Findings from the first full run** (the five spike samples were not enough, as the spike warned): the first run packed only 627 of 1 640 meshes. Two source layouts that no sample had were found on real data and are now read, with hand-built fixtures:

1. Road and lane-marking meshes store, per polygon, its **perimeter contour** (a side count and vertex-instance indices) and **no triangle container**. The triangles are derived (a contour of 3 is one triangle; larger ones are ear-clipped). The winding was checked against the stored normals of the whole package: 384 261 of 384 289 triangles (99.993 %) have a geometric normal that agrees with the stored one after the frame conversion, so the order of the contour is the same clockwise-in-the-editor order of the stored triangles.
2. Some meshes (25 lane-marking nodes) store the attribute arrays **indexed by element id up to the last allocated id**, free slots included, instead of one value per allocated element; both forms are read.

**Result on the pinned tarball** (two full extractions, run at once on the same disk, 27.7 min wall and 13.4 min CPU each):

| | |
|---|---|
| Seed meshes of the Town05 closure | 1 640 read, **1 640 packed**, 0 skipped (no `no_source`, no unsupported layout, no damaged source); 23 more meshes placed by the levels are excluded by the deny-list (vehicles, signage words); 0 placed meshes missing from the tarball |
| Other non-denied meshes | 31 120 not read (not placed by the map) |
| Level of detail | 13 meshes have more than one level; level 0 is packed |
| Polygons over 3 sides | 0 meshes with a contour above 3 sides or fewer polygons than triangles (all contours are triangles) |
| Geometry | 426 088 render vertices, 385 705 triangles; median mesh 2 536 bytes, largest 1 131 608 bytes (33 486 triangles) |
| Mesh section | 13 483 958 bytes (3.1 % of the package) |
| Slots | 2 040 in 1 640 meshes (1 439 meshes with one slot, 166 with two, 25 with three, 4 with four); 1 819 point to one of the 160 materials, 221 (10.8 %) have no extracted material (engine material, a material the deny-list drops, one not in the tarball) |
| Package | 436 812 288 bytes (texture PNGs 420 730 119), SHA-256 `5f3d1342...1f1f2`; 1 946 files |
| Determinism | the two extractions are byte-identical (same SHA-256, `cmp`; the mapping file is identical too) |
| Sanity gate | 0 meshes rejected while writing; `carla-art verify`: `ok: 1946 files, 303 textures, 160 materials, 1640 meshes (426088 vertices, 385705 triangles, 13483958 bytes)` |

**Visual check.** Three meshes were read back **from the package** with `carla-art export-mesh` (not from the source) and drawn with matplotlib from the OBJ: an eight-storey block 8.4 x 8.6 x 17.4 m with its floors, windows and a flat roof; a 12-sided tower 18 x 18 x 41 m; and a curved road piece of 127 x 156 m with its lane panels. All three are recognisable and have the right proportions in metres, Z up.

**Placements.** Not extracted (the package holds each mesh once). How they are stored and what it takes is in `docs/ART_PACKAGE.md`, "Placements (design note)": actors and components of the sublevels with `RelativeLocation/Rotation/Scale3D` structs, an `AttachParent` chain, Blueprint actors whose meshes live in the Blueprint class, and instanced and foliage components with per-instance arrays; about 4 to 7 days, Blueprint templates being the risk.

**Open points.** The textures stay unresized (436 MB package). Only UV0 and level of detail 0 are carried. 221 slots have no material (they render with a default). The 23 level-placed meshes excluded by the deny-list leave holes in the map (not extracted, so a presentation layer must tolerate absent meshes). Whether a mesh is CARLA-made is not decidable here; the package stays `pending_verification`. Vehicles are a separate decision (H3-10).

## Art extractor, stage 3: placements (H3-11, built)

`carla-art extract` now also writes `placements.json` (format version 3): where every mesh of the package stands in Town05, in the project frame, with its override materials. Layout, conventions, the typed skips and the `verify` gate are in `docs/ART_PACKAGE.md` ("Placements"); this section is the result on the pinned tarball.

**Approach.** The levels (`.umap`) and every Blueprint package placed by them are read whole (they are small: 557 Blueprints, ten levels, all under the 256 MiB and 64 MiB limits), decoded to actors, components, relative transforms, attachment and `OverrideMaterials`; the world transform is composed up the attachment chain in the editor frame and converted once to the project frame. Instanced components are read from their bulk `FMatrix` data. Blueprint components take their mesh and relative transform from the Blueprint's `_GEN_VARIABLE` templates, searching the class and then its parent classes. Everything is clean-room, from the bytes.

**Result** (two full extractions at once on the same disk, 46.7 min wall each, identical SHA-256 `bb264e5d0f5bd5c83519c8e9c341c5b2a4951a0e74ad9048b59e14971314de49`, 694 613 504 bytes; `placements.json` is 1 917 663 bytes):

| | |
|---|---|
| Placements written | **12 380**: 5 002 from Blueprint actors (street lights, props, the wall splines of `BP_RepSpline`), 2 101 static mesh actors, 5 277 foliage instances; 0 of the kind `instanced` (the level's own instanced meshes are all in Blueprint actors or foliage) |
| By level | 766 buildings, 4 979 foliage, 643 ground, 2 335 layout, 593 props, 726 street lights, 2 338 walls, and 0 in the others |
| Distinct meshes placed | 1 630 of the 1 676 in the package |
| Dropped (mesh not in the package) | 44, all `mesh_denied` |
| Components not placed, by reason | `engine_mesh` 66, `no_mesh` 64, `instanced_without_instances` 24, `blueprint_denied` 8, `scale_out_of_range` 1 (the sky dome) |
| Not placed by class | 42 landscape components and 1 gizmo (terrain); 3 Blueprint classes not found in the tarball |
| Transform checks | 0 sheared matrices, 0 components attached to the actor root by default, 0 level transforms |
| Second stream | 21 meshes were needed by a Blueprint that comes after them in the tarball; a second decompression of the tarball read them |

**Sanity against the OpenDRIVE roads** (`data/raw/carla/Town05.xodr`, centrelines sampled every 2 m, independent Python reader of the package): placements span x -516..546 m, y -407..574 m, z -67..79 m; the road network spans x -271..202 m, y -200..199 m, so 69.9 % of the placements are inside the road box (the rest is foliage and the outer wall ring). Distance to the nearest road centreline: 27.7 % within 5 m, 60.4 % within 20 m, 77.9 % within 50 m, 96.6 % within 200 m, median 14.1 m. The 872 meshes from the buildings folder: 87.8 % within 30 m and all within 60 m of a road, only 0.3 % on a road (under 4 m). The 4 166 meshes at least 5 m high and 6 m wide (buildings by size, mixing trunks of the wall ring and tall props): 25.9 % within 30 m, 64.6 % within 120 m, 1.6 % on a road. **The overlap with roads is a plausibility check, not proof**: foliage and the outer wall ring are far from roads by design. The top-down plot (`target/tmp/an/placements_over_roads.png`) shows the street lights and walls following the carriageways and the buildings in the blocks between them; an assembled render of a 330 m window (`target/tmp/an/assembled_scene.png`, 5 013 placements, 2.3 million triangles) shows a coherent town with the asymmetric buildings upright and in their blocks.

**What the first runs found** (kept as the record): (1) the first full run stopped with `21 meshes placed by a level of the map were seen before that level and not read`, the ordering risk named at design time; it is now a second stream (`read_late`), with a fixture that puts the Blueprint last. (2) With both `Town05` and `Town05_Opt` the placements doubled (10 621 of about 12 000 coincide), hence `--levels`. (3) `verify` rejected 1 of 12 381 placements: the sky dome, at z -73 000 m with a scale of 10^6; it is now a typed skip. (4) 236 `no_mesh` skips on the samples turned out to be Blueprints whose parent class was missing from the sample; the full run has 64, the construction-script Blueprints.

## Art extractor, stage 4: vehicles (H3-10, built; LOCAL USE ONLY)

Owner decision, under their own responsibility: the 39 catalogue vehicles are extracted **complete**,
manufacturer emblems and designs included, for personal local use only. The trademarks are not covered
by the CARLA permission, so the exception is enforced by gates (flag, `data/raw/` only, package name,
manifest fields, CI check); see `docs/ART_PACKAGE.md`, "Vehicle package". The map package and its deny-list
are unchanged.

```
cargo run --release -p carla-art -- extract-vehicles data/raw/carla-content/20231108_c5101a5.tar.gz \
  --i-accept-local-only --out data/raw/carla-content/art/vehicles.carsymart \
  --mapping data/raw/carla-content/art/vehicles-mapping.json --cache data/raw/carla-content/art/vehicles-cache
cargo run --release -p carla-art -- verify data/raw/carla-content/art/vehicles.carsymart
cargo run --release -p carla-art -- export-vehicle data/raw/carla-content/art/vehicles.carsymart --out-dir target/tmp --id fire-truck
```

**Layout findings.** The vehicles exist twice: as a *skeletal* mesh (`SK_*`, a body skinned to `Vehicle_Base`
plus the bones `Wheel_Front_Left/Right`, `Wheel_Rear_Right/Left`, 17 sections for a typical car, all
data inline in the uncooked package) and as a *static* mesh of the whole parked car in one piece (same
triangles, no separable wheels, plus `SM_sc_*` collision). The Blueprints are small: the `VehicleMesh`
component names the skeletal mesh, `WheelSetups` names the wheel bones and which ones do not steer; the
Blueprint of a factory-spawned vehicle id is graph code, so the catalogue id -> Blueprint table is
editorial (`vehicle_table.rs`, validated by the bounding box). Two-wheelers use a rig with 15 bones
(`RearWheelGeo`, `FrontWheelGeo`, pedals, handlebars, seat) and physics bones `Wheel_*` without
vertices; one bicycle Blueprint does not reference its own rig (only the rider), so its rig is an explicit
override. The skeletal reader was reversed clean-room from the bytes (no GPL code).

**Real result** (pinned tarball, streamed once per run, 44 711 entries, 2 431 packages in scope): 39 of 39
vehicles (32 four-wheeled, 7 two-wheeled), 181 meshes (39 bodies and 142 wheels), 1 176 824 vertices,
1 423 654 triangles (39 152 952 bytes of blobs), 175 materials, 246 textures (741 889 019 bytes of PNG),
package 781 691 904 bytes, 515 slots of which 1 unresolved (1 material and 78 textures referenced but absent
from the tarball). Skips: none (the typed reasons are counted by `extract-vehicles`; an earlier build skipped
three cars whose wheel roles collapsed because a few seam triangles bridging a wheel and the body stretched
the wheel box, now kept with the body, 275 triangles in total, and one bicycle whose rig was not referenced
and whose width the width gate rejected, see below). `verify` passes; source SHA-256 `9287d628...eecba8b`.

**Size against the catalogue.** All 32 cars and the two-wheelers' lengths are within 1.0 %. Seven
two-wheelers are flagged (> 15 %) on width or height because their catalogue figures include the rider
and handlebars: city-bicycle -50.2 % width, cross-bicycle -32.9 % height, road-bicycle -35.8 % width and
-36.8 % height, scooter -22.3 %, cruiser -22.6 %, sport -24.6 %, supersport -18.2 % height. The gate
rejects a car when any axis deviates more than 50 %, a two-wheeler only on length. Wheelbase of the baked
wheels against the catalogue estimate: 20 of 39 within 5 %, 1 over 15 % (light cab-over truck, -17.2 %:
the catalogue value is an estimate and the truck has a long rear overhang).

**Wheels.** The wheel is separate geometry on its own bone; the baked pivot is the centre of the wheel
box, at most 11.5 cm from the bone (rim offset), and the roles are derived from the bone positions.
Dual rear wheels are not modelled by the rig (one bone per wheel).

**Determinism.** Two full extractions of the real tarball give byte-identical packages (SHA-256 `9ef5fa43dad0c136f4744a21e0fa72854d213ba95a2321734f44dbe78fec34ae`) and identical mappings (`b32b2798620525973bc6e305abfce60fcf5442e50e6a15177aba6bf2c4f552ad`).

**Not done.** The owner has not seen this map in Godot. Signals and objects of the file are ignored by the importer; traffic lights are synthetic. 32 of 486 lanes (6.6 %) are outside the largest strongly connected component of the lane graph. The source copy is not verified identical to CARLA 0.9.15 (see the version caveat).


## Content inventory and extraction feasibility (H3-7)

Inventory of the pinned content tarball (`20231108_c5101a5`, 21 562 285 126 bytes, SHA-256 `9287d628...eecba8b`): `docs/CARLA_CONTENT_INVENTORY.md` (counts and sizes; the per-file list is 10.7 MB, 2.2 MB gzipped, and stays local in `data/raw/carla-content/inventory.json`, regenerated by `carla-inventory`, see that file). Streaming the tarball once takes about 10 minutes on this machine (gzip is sequential and the disk is the limit); the tool pipes the tarball through the system `gzip -dc` (Linux only; no new crate, so the dependency firewall and its allowlist are untouched), reads the tar stream with a small built-in reader, hashes every file as it is read and never extracts anything. Everything below is an observation about this tarball, not a legal finding.

**What is in it.** 43 337 regular files, 25.1 GB uncompressed: 42 858 `.uasset`, 324 `.umap`, 20 `.xodr` (including the exact 0.9.15 `Town05.xodr` in `Maps/OpenDrive/`), 26 `.fbx`, 1 `.obj`, a few PNG/TGA, 7 `.pcd` point clouds (1.5 GB, `HDMaps`). There is no `.uexp`, no `.ubulk` and no audio or font file. Static content is about 20 GB: textures about 13 GB, meshes about 4 GB.

**Licence file in the tarball.** The root `LICENSE` (251 bytes) is a generic Creative Commons Attribution 4.0 notice for the whole content; it names no exceptions, which is consistent with, not a substitute for, the written statements that third-party content keeps its own licence.

**Third-party signals.** The path heuristics found nothing named after a marketplace, Megascans/Quixel, Synty, "UE-Only", a font or audio. The only hint that fires is `vehicle_brand` (1 210 files under vehicle folders whose names contain a maker). The absence of hints says only that paths were cleaned, not that origin is known: CARLA confirmed there is no inventory of origins. Provenance has to come from the packages themselves (for example `AssetImportData` source paths, see below) and from review.

### Format findings

The assets are **uncooked editor packages**, not cooked ones: legacy header with the editor tag, `FileVersionUE4` 518 or 522 depending on the file (saved by different editor builds), tagged properties with editor-only data (`AssetImportData`, `BuildSettings`, `SourceModels`), everything inline in one `.uasset` (that is why there are no `.uexp`/`.ubulk`). Consequences, checked on samples extracted to `target/tmp` only (a prop mesh, a building mesh, a bush mesh, a texture, a material, one `.fbx`):

| Item | Finding |
|---|---|
| Textures (`UTexture2D`) | The editor **source** is embedded: the sample (256x256 RGBA) holds a complete PNG (`bPNGCompressed`), found and decoded with Pillow. No cooked mip chain, so CUE4Parse reports `PF_Unknown`, 0x0, no mips and cannot decode it. A small reader of the source bulk data is enough. |
| Static meshes (`UStaticMesh`) | `RenderData` is **absent** (it is built by the editor, not saved). The geometry is in `SourceModels` as a zlib-compressed bulk block (80 130 bytes inflated from 21 715 for the trash can), which is the editor's mesh description, not a vertex/index buffer. Positions, UVs and normals are present and are now read by an own parser (stage 2 spike, last section); no open tool was found that parses it. |
| Materials (`UMaterial`, `MI_*`) | The expression graph is readable (CUE4Parse lists `MaterialExpressionTextureSample` nodes and parameters), so base colour, normal and ORM texture references can be recovered; the shader itself is not portable and would be re-authored as PBR constants plus textures. |
| `.xodr` | Plain text; `Maps/OpenDrive/Town05.xodr` is **byte-identical** to the ScenarioRunner copy pinned above (same SHA-256 `7edc53b0...`, checked 2026-12-12), which closes the version caveat: that file is the 0.9.15 one. |
| `.fbx`/`.obj` | Only 27 files (Houdini building pieces); trivially readable by any glTF converter. |

### Tools (primary sources: project pages and package registries, 2026-12-12)

| Tool | Language | Licence | Notes |
|---|---|---|---|
| CUE4Parse (<https://github.com/FabianFG/CUE4Parse>, NuGet `CUE4Parse`, `CUE4Parse-Conversion`) | C# | Apache-2.0 | UE4 and UE5; has `UStaticMesh`, `UTexture2D`, `UMaterial`. Opened all 5 sample packages and listed exports with class names at `GAME_UE4_26`. Targets cooked data: meshes and textures come out empty here (see above). The best choice for **cooked** CARLA (see design). |
| UAssetAPI (<https://github.com/atenfyr/UAssetAPI>) | C# | MIT | Low-level read/write of cooked and uncooked `.uasset`, about 4.13 to 5.7. Gives raw exports and properties; no mesh or texture decoding. Good for reading the editor bulk data by hand. |
| `unreal_asset` (crates.io 0.1.16, <https://github.com/AstroTechies/unrealmodding>) | Rust | MIT | The only Rust route. Its export modules are data table, class, enum, function, level, normal, property, string table, struct, raw; no static mesh, texture or material export. Crate last published 2023-07; no UE4.26-specific guarantee found. |
| FModel (<https://github.com/4sval/FModel>) | C# GUI | GPL-3.0 | Front end over CUE4Parse; GPL means it must not be linked or copied into the project. Not needed. |

**Rust-only route.** It exists only in part: `unreal_asset` can parse the package tables and tagged properties and hand back raw export bytes, and the rest (PNG source, zlib block, mesh description) is plain zlib and PNG, doable with `flate2`/`png` in an offline converter app. The core must not depend on any of this. An offline converter app (like `carla2carsymmap`) outside the core crates is consistent with `AGENTS.md`; using a C# tool for exploration or as an oracle is acceptable, linking it into the shipped product is not.

### H3-8: signals and objects (built) and the H3-9 design (stage 1 built, see the last section)

**H3-8, data from the `.xodr`** (built; results in the next section; this is the design as it was proposed). `Maps/OpenDrive/Town05.xodr` has 59 `<signal>` and 138 `<object>` elements (in 211 `<signals>` and 87 `<objects>` blocks). Extend `sim-map` to parse `signal`, `signalReference` and `object` (position by road s/t, type, name, orientation, heading, `userData`), keep them in the map model, and put them into the package as a new optional `map.objects.json` (declared in the manifest), without a `schema_version` bump while old readers ignore it. Real signals replace the synthetic traffic lights only where a controller/signal exists; the rest stays synthetic and labelled so. Risk: low; the `.xodr` is CARLA-authored data, but `userData` strings can name Unreal assets, which must not leak third-party names into the package.

**H3-9, art extractor** (about 1-2 weeks; two stages):

1. *Textures and materials first (small risk, high value).* `apps/carla-art` (offline, no game dependency): read the package tables, extract the embedded PNG/raw source of each `T_*`, read each material's texture references and constants, and write KTX2/PNG plus a small JSON material. Scope by map: Town05 names 1 532 files (534 MB), so a first target is a few hundred meshes and about 1 GB of textures. Resize to a budget (for example 1024 px) and use WebP/KTX2 so a map stays under about 100 MB.
2. *Meshes.* Two options with a real fork:
   - **A. Parse the uncooked mesh description** from `SourceModels` (own parser, working from the sample bytes; format knowledge comes from the engine's documented serialization, so this needs a careful clean-room pass and a fuzzed reader). Risk: medium-high (undocumented format, several versions 518/522), cost about 1 week for static meshes.
   - **B. Use the cooked CARLA 0.9.15 release** (<https://carla-releases.s3.us-east-005.backblazeb2.com/Linux/CARLA_0.9.15.tar.gz>, 8 386 636 048 bytes by HTTP HEAD; not downloaded) whose pak holds cooked `.uasset/.uexp/.ubulk` with `RenderData`; CUE4Parse reads that and CUE4Parse-Conversion writes glTF/PSK. Risk: low for parsing, but a second 8.4 GB download, a C# oracle or converter run outside the core, and unverified that its content equals this tarball. Recommended to verify first with one pak file.
   Recommendation: try B on three samples before committing to A; keep A as fallback. Vehicles last (1 663 files, 1.98 GB, maker names in 1 210 paths).

**Output format.** Meshes to glTF 2.0 (`.glb`) with external texture references, one file per asset plus a placement list from the `.umap` (Town05.umap is 43 MB) or from the OpenDRIVE objects. Textures as KTX2 or PNG.

**Format change.** Do not put art in the `.carsymmap` map package (it carries road data under a 32 MiB limit and is installed everywhere). Add a separate **art package** type, for example `.carsymart` (same zip layout: `manifest.json`, `LICENSES`, `ATTRIBUTION`, `glb/`, `textures/`, `placements.json`), referenced from the map manifest by id and version, optional at load time so the server and CLI keep working without it (D01-D12: the simulation never needs it; Godot only presents it). Each art package gets its own manifest record `pending_verification` and `ships_in_distribution: false` until reviewed, and the checker already blocks distributing it.

**Provenance to keep per asset:** source path in the tarball, SHA-256, the `AssetImportData` source file name when present (it often names the original DCC file and sometimes the author), and the inventory hints. A reviewer works from this list.

**Open points.** The exact status of the 7 `.pcd` point clouds and `HoudiniEngine` pieces is unknown; fonts and audio are absent; no tool here can verify whether a given mesh is CARLA-made.

## Signals and objects in the package (H3-8, built)

What changed, with the proposal above as the base:

- **`sim-map`** (`objects.rs`): `read_objects` reads `<signal>`, `<signalReference>`, root `<controller>` and `<object>` into `MapObjects` (neutral data, bounded, typed errors, stable order, generated ids). It is opt-in: `LaneGraph::from_xodr` does not read them; `LaneGraph::with_objects` attaches and validates them. The fields, the allow-list and the limits are in `docs/MAP_FORMAT.md`.
- **Package** (`sim-assets`): optional fourth entry `map.objects.json`, declared in `files`; no `schema_version` bump. An old reader rejects such a package with a clear error (`package entry map.objects.json is not part of a map package`), because it demands exactly three entries and two `files`; it cannot ignore the entry, so the "old readers ignore it" idea of the proposal does not hold for readers that are already published. Packages without objects are byte-identical to before.
- **Converter**: reads the objects from the original file (the minifier drops the `userData` that holds the turn relation), writes them to the package, and now **drops authoring data from the packaged `.xodr`**: every `userData` element and the `name`/`text` of signals, objects and controllers. This is the licence safeguard of the proposal ("`userData` strings can name Unreal assets"): before this change the packaged map still carried `Sign_Stop`, `Signal_3Light_Post01`, RoadRunner scene and lane GUIDs. Roads and lanes keep their `name`. `--no-objects` leaves the objects out.
- **Traffic** (`sim-traffic`): where a map controller governs an incoming lane of a junction, that lane's signal head takes the controller's phase (`sequence` rank among the junction's controllers) and is labelled `plan_source: "map"`; the other lanes of the junction, and junctions without controllers, stay synthetic and labelled so. Durations are always assumed (OpenDRIVE has no cycle times). A controller governs the road its signals stand on and every road with a `signalReference` to them: on a connecting road, the lanes that lead into it; on an ordinary road, the lanes that run the way the signal faces and end at a junction. `SignalConfig::map_signals` (default on) turns this off.
- **API**: `get_map_info`/`validate_map` for a package report `summary.objects` (counts) when the package has them. The objects themselves are not exposed through the API, CLI or MCP.

**Town05 numbers** (pinned file, `town05` 1.1.0): 59 signals (54 traffic lights, all dynamic and in a controller; 5 stop signs), 211 signal references (106 straight, 54 right, 51 left; all point to a dynamic signal or a stop sign), 53 controllers (52 with one signal, 1 with two; `sequence` 0 to 3), 138 objects (66 crosswalks, 57 road markings, 10 stop lines, 5 sign posts). `map.objects.json` is 108 708 bytes; the package is byte-identical in two runs (`436227c5`). The signals stand on connecting roads (54 of 59); the references are all on connecting roads.

**Traffic before and after** (`apps/carla2carsymmap/tests/traffic.rs`, seed 7, 20 000 ticks, signals seed 3; the run is deterministic, so debug and release give the same figures): 21 junctions get 150 heads; synthetic only: all 150 synthetic, two phases, cycle 50 s; with the map: 111 heads from the map in 15 junctions and 39 synthetic (6 junctions have no controller), up to 4 phases (cycle 100 s).

| Vehicles | Signals | Longest stop | Mean speed | Despawned |
|---|---|---|---|---|
| 100 | synthetic | 41.9 s | 5.34 m/s | 0 |
| 100 | from the map | 73.3 s | 4.18 m/s | 0 |
| 200 | synthetic | 81.0 s | 4.48 m/s | 0 |
| 200 | from the map | 73.7 s | 3.92 m/s | 0 |

Both pass the same criteria (stop under 150 s, mean over 2 m/s). Traffic is slower with the map because junctions with four controllers give each approach a quarter of the cycle instead of half; that is what the map says, with assumed durations.

**Limits and open points.** The phases are an order, not a plan: no green times exist in the data. The `signalReference` `turnRelation` is stored but traffic does not use it (all connecting roads of an approach share its controller's phase). Signals of unknown kind, `validity` lane ranges and `<junction><controller>` entries are not read. The packaged `.xodr` still has road, junction and lane names. The H3-9 art design above is unchanged.

## Art extractor, stage 1: textures and materials (H3-9, built)

`apps/carla-art` implements stage 1 of the design above (format and rules: `docs/ART_PACKAGE.md`). It is an offline converter outside the core: it adds no external crate (the allowlist of `tests/architecture` is unchanged), streams the tarball **once** with the `carla-inventory` tar reader behind the system `gzip -dc`, and writes `data/raw/carla-content/art/town05.carsymart` plus a local id mapping. Two readers are its own, because no compression, image or Unreal crate is allowed: zlib/DEFLATE with an output limit, and the tables and tagged properties of the editor packages. The sources of the format knowledge are the packages themselves (checked on samples) and the public descriptions of the Unreal package layout; CUE4Parse was not used (it cannot read uncooked textures, see above) and no GPL code is linked.

**Findings that changed the design.** (1) A texture's source PNG is not always next to its export: it is either raw right after the exports or inside Unreal's chunked zlib container (tag, chunk size, totals, a size table, one zlib stream per chunk); both are read. (2) The `bPNGCompressed` flag is omitted when false, so only an explicit `true` means a PNG source; 138 of the 4 069 non-denied textures have a raw (for example 16-bit) source and are skipped. (3) Some structs (material inputs) have their own binary form; they are skipped by size so one of them does not lose a whole material. (4) CARLA materials are almost all instances of a few master materials, whose texture, scalar and vector parameters are enough; the expression graph is not evaluated. (5) Meshes carry only the materials they use; the placement of Town05's meshes is in the imports of its sublevels (`Maps/Sublevels/Town05_Opt/*.umap`), so the closure of the map is those imports plus the packages named after the map.

**Result on the pinned tarball** (run twice, byte-identical):

| | |
|---|---|
| Tarball SHA-256 | `9287d628...eecba8b` (the pinned one, computed on the stream) |
| Entries / packages read / unparsed | 44 711 / 40 036 / 0 |
| Static mesh headers read (geometry never read) | 32 760 |
| Levels of the map read | 11 |
| Materials / material instances read | 846 / 1 524 |
| Textures seen (not denied) / skipped, source not PNG | 4 069 / 138 |
| Excluded by the deny-list, by reason | vehicle folders 2 545; `plates` 136, `plate` 7; `banner` 66; `billboard` 28; `advert` 13; `poster` 10; `logo` 10; `carlacola` 11; `c3` 5; `micro` 2 (2 833 packages) |
| Closure of Town05 | 1 679 seed packages (1 640 are meshes), 163 material packages referenced (1 not in the tarball, 2 denied, 12 parents folded), 333 texture references (303 distinct images; 2 engine textures and 33 bindings with no slot not carried) |
| Package | 160 materials (144 with textures, 16 constants only; 14 masked, 13 two-sided), 303 textures, 420 730 119 bytes of PNG, 421 128 704 bytes in all, SHA-256 `586c226c...a429e89` |
| Texture slots | base colour 140, normal 132, packed ORM 127, opacity 2, emissive 1; colour factor on 90 materials, roughness on 3, metallic on 1 |
| Image sizes | 1024 px 119, 512 px 105, 2048 px 48, smaller 31 |
| Time | 36.5 min wall, 814 s user (two extractions running at once on the same disk) |

All 303 PNG files decode with Pillow, and their sizes equal the ones in `materials.json`. No source name, authoring path or `Static/` path is inside the package (a test and a search of the real one).

**Deviations from the design.** Textures are not resized or converted to KTX2 or WebP: no image library is allowed and writing an encoder was out of scope, so the package is 421 MB, not under 100 MB. The Town05 set is the closure of its levels, not "a few hundred meshes": materials are not shared per mesh but per package, so the 160 materials cover 1 640 meshes. Vehicles are excluded entirely (stage 3 of the order of work), as are textures of any package whose path carries a maker, model, logo or plate word; the list over-excludes on purpose.

**Open points.** The `micro` and `c3` exclusions are brand words used as plain words (a skin texture, a building code); a reviewer may want them back. 16 materials have no texture (constants only). The deny-list is on names: a texture whose pixels show a logo under a harmless name is not detectable here and is why the package stays `pending_verification`. Stage 2 (meshes) is built, see the next sections.

## Art extractor, stage 2 spike: static mesh geometry (H3-9, spike done)

**Question.** Can the geometry of the uncooked static meshes of the pinned tarball be recovered with an own, clean-room parser (option A), or does stage 2 need the cooked 0.9.15 release (option B, 8.4 GB, not downloaded)?

**Answer: option A is viable.** `apps/carla-art/src/mesh.rs` (`carla-art probe-mesh <mesh.uasset> [--obj out.obj]`) reads the positions, the three UV sets, the normals, the triangles, the polygon groups and the slot name of each group, and maps the slots to the materials of the mesh through `StaticMaterials`. The layout is in `docs/ART_PACKAGE.md`, section "Mesh source layout". One correction to the stage 1 note: the leading `520` of the inflated block is the vertex count of the sample, not a version; the block is a sequence of element containers, attribute sets and triangles, not a versioned FRawMesh.

**Samples** (extracted from the tarball by an early-exit scan to `data/raw/carla-content/samples/`, git-ignored; vehicles and brand items not touched, and `probe-mesh` applies the deny-list to the file name):

| Sample | Vertices | Instances | Triangles | Slots | Bounding box in metres (X, Y, Z) | Area m2 | Volume m3 |
|---|---|---|---|---|---|---|---|
| trash can (`SM_TrashCan01`) | 118 | 576 | 192 | 1 | -0.32..0.32, -0.28..0.28, 0..0.85 | 1.82 | 0.115 |
| bush (`SM_oldBush_01`) | 27 | 96 | 32 | 1 | -0.20..0.20, -0.20..0.20, 0..0.48 | 0.76 | 0 (open) |
| house (`SM_House03`) | 523 | 2 916 | 972 | 4 | -9.12..8.09, -6.89..9.03, -0.07..8.78 | 886.6 | 1 358 |
| terraced house (`SM_TerracedHouse02_1`) | 480 | 2 547 | 849 | 7 | -4.93..4.93, -4.47..4.48, 0..7.39 | 466.4 | 409.5 |
| building (`SM_buildingTown05_Opt_1slot`, in Town05) | 520 | 2 340 | 780 | 1 | -24.4..23.7, -17.2..19.0, -15.0..73.1 | 11 816 | 3 765 |

**Checks** (all five): every instance, vertex, polygon and group index is in range, no non-finite position, no unused vertex, unit normals (the terraced house has two degenerate triangles with zero normals), UVs inside 0..1 except a tiling range on two meshes, sizes plausible in metres (a 0.85 m bin, a 7.4 m terrace house; Z from 0, up), the polygon groups of the houses use every slot (7 of 7, 4 of 4) with names that match `StaticMaterials` one to one, the signed volume is positive after the frame conversion (negative before, which fixes the handedness), and the area and volume of the houses are of a house. A quick look of the OBJ written to `target/tmp` (front and top views drawn with matplotlib) shows a recognisable bin with lid and handles, a house with its roof and a terrace facade with windows, door and cornice. Not done: rendering in Blender or Godot, and a comparison against an independent reader (none exists for uncooked data).

**Cost of the full extraction** (not started): about 3-4 days. The reader exists; what is left is a mesh section in the `.carsymart` format (positions, indices, UV sets and normals per mesh and one slot table per mesh pointing to the stage 1 material ids; quantisation to keep 1 640 meshes small), the closure of the map reusing the stage 1 pass (meshes are spilled like textures, they are small: 100-200 kB each), the run over the tarball (one pass, 20-40 min) and a verification that checks every mesh. Meshes under `Static/Building/00_Opt/Bridge/SM_MERGED_*` are 768-782 bytes and carry no source (typed `NoSource`); they and other geometry that is not a static mesh (HLOD, instanced foliage) will be counted in the report.

**Risks.** (1) Five samples is little: a mesh with polygons of more than three sides, an attribute type not seen, or a source model of another editor version is untested and would be a typed error, not a silent loss. (2) Meshes with several source models are read (LODs) but only the first is meant for the package. (3) Some meshes (leaf cards, foliage) are open surfaces, so volume is not a general check; the checks above are per-index validity and bounding boxes. (4) The editor geometry is the source before the engine's own processing (no lightmap UVs, no tangents are carried): enough for a presentation layer, which computes them. (5) The deny-list works on package names; a mesh whose shape is a logo under a harmless name is not detectable, as for textures.

## Art extractor, stage 2: static meshes (H3-9, built)

`carla-art extract` now also packs the geometry of every static mesh of the Town05 closure into the same `.carsymart` (format version 2: `meshes.json` with a slot table per mesh, `meshes/gNNNN.msh` blobs; layout and rules in `docs/ART_PACKAGE.md`, "Meshes" and "Mesh blobs"). The reader of the spike (`mesh.rs`) is the source; `meshpack.rs` encodes level of detail 0 (positions, normals as snorm16, UV0, indices grouped by slot) in the project frame and decodes it strictly. The pass is still **one** pass over the tarball: the 11 levels of Town05 come before the meshes in the tarball, so a mesh is read only when its path names the map or a level already listed it (1 640 of 32 760), and `--all-meshes` reads every non-denied mesh if that ever stops being true (a level after the mesh it places is a typed error, never a silent loss).

**Findings from the first full run** (the five spike samples were not enough, as the spike warned): the first run packed only 627 of 1 640 meshes. Two source layouts that no sample had were found on real data and are now read, with hand-built fixtures:

1. Road and lane-marking meshes store, per polygon, its **perimeter contour** (a side count and vertex-instance indices) and **no triangle container**. The triangles are derived (a contour of 3 is one triangle; larger ones are ear-clipped). The winding was checked against the stored normals of the whole package: 384 261 of 384 289 triangles (99.993 %) have a geometric normal that agrees with the stored one after the frame conversion, so the order of the contour is the same clockwise-in-the-editor order of the stored triangles.
2. Some meshes (25 lane-marking nodes) store the attribute arrays **indexed by element id up to the last allocated id**, free slots included, instead of one value per allocated element; both forms are read.

**Result on the pinned tarball** (two full extractions, run at once on the same disk, 27.7 min wall and 13.4 min CPU each):

| | |
|---|---|
| Seed meshes of the Town05 closure | 1 640 read, **1 640 packed**, 0 skipped (no `no_source`, no unsupported layout, no damaged source); 23 more meshes placed by the levels are excluded by the deny-list (vehicles, signage words); 0 placed meshes missing from the tarball |
| Other non-denied meshes | 31 120 not read (not placed by the map) |
| Level of detail | 13 meshes have more than one level; level 0 is packed |
| Polygons over 3 sides | 0 meshes with a contour above 3 sides or fewer polygons than triangles (all contours are triangles) |
| Geometry | 426 088 render vertices, 385 705 triangles; median mesh 2 536 bytes, largest 1 131 608 bytes (33 486 triangles) |
| Mesh section | 13 483 958 bytes (3.1 % of the package) |
| Slots | 2 040 in 1 640 meshes (1 439 meshes with one slot, 166 with two, 25 with three, 4 with four); 1 819 point to one of the 160 materials, 221 (10.8 %) have no extracted material (engine material, a material the deny-list drops, one not in the tarball) |
| Package | 436 812 288 bytes (texture PNGs 420 730 119), SHA-256 `5f3d1342...1f1f2`; 1 946 files |
| Determinism | the two extractions are byte-identical (same SHA-256, `cmp`; the mapping file is identical too) |
| Sanity gate | 0 meshes rejected while writing; `carla-art verify`: `ok: 1946 files, 303 textures, 160 materials, 1640 meshes (426088 vertices, 385705 triangles, 13483958 bytes)` |

**Visual check.** Three meshes were read back **from the package** with `carla-art export-mesh` (not from the source) and drawn with matplotlib from the OBJ: an eight-storey block 8.4 x 8.6 x 17.4 m with its floors, windows and a flat roof; a 12-sided tower 18 x 18 x 41 m; and a curved road piece of 127 x 156 m with its lane panels. All three are recognisable and have the right proportions in metres, Z up.

**Placements.** Not extracted (the package holds each mesh once). How they are stored and what it takes is in `docs/ART_PACKAGE.md`, "Placements (design note)": actors and components of the sublevels with `RelativeLocation/Rotation/Scale3D` structs, an `AttachParent` chain, Blueprint actors whose meshes live in the Blueprint class, and instanced and foliage components with per-instance arrays; about 4 to 7 days, Blueprint templates being the risk.

**Open points.** The textures stay unresized (436 MB package). Only UV0 and level of detail 0 are carried. 221 slots have no material (they render with a default). The 23 level-placed meshes excluded by the deny-list leave holes in the map (not extracted, so a presentation layer must tolerate absent meshes). Whether a mesh is CARLA-made is not decidable here; the package stays `pending_verification`. Vehicles are a separate decision (H3-10).

## Art extractor, stage 3: placements (H3-11, built)

`carla-art extract` now also writes `placements.json` (format version 3): where every mesh of the package stands in Town05, in the project frame, with its override materials. Layout, conventions, the typed skips and the `verify` gate are in `docs/ART_PACKAGE.md` ("Placements"); this section is the result on the pinned tarball.

**Approach.** The levels (`.umap`) and every Blueprint package placed by them are read whole (they are small: 557 Blueprints, ten levels, all under the 256 MiB and 64 MiB limits), decoded to actors, components, relative transforms, attachment and `OverrideMaterials`; the world transform is composed up the attachment chain in the editor frame and converted once to the project frame. Instanced components are read from their bulk `FMatrix` data. Blueprint components take their mesh and relative transform from the Blueprint's `_GEN_VARIABLE` templates, searching the class and then its parent classes. Everything is clean-room, from the bytes.

**Result** (two full extractions at once on the same disk, 46.7 min wall each, identical SHA-256 `bb264e5d0f5bd5c83519c8e9c341c5b2a4951a0e74ad9048b59e14971314de49`, 694 613 504 bytes; `placements.json` is 1 917 663 bytes):

| | |
|---|---|
| Placements written | **12 380**: 5 002 from Blueprint actors (street lights, props, the wall splines of `BP_RepSpline`), 2 101 static mesh actors, 5 277 foliage instances; 0 of the kind `instanced` (the level's own instanced meshes are all in Blueprint actors or foliage) |
| By level | 766 buildings, 4 979 foliage, 643 ground, 2 335 layout, 593 props, 726 street lights, 2 338 walls, and 0 in the others |
| Distinct meshes placed | 1 630 of the 1 676 in the package |
| Dropped (mesh not in the package) | 44, all `mesh_denied` |
| Components not placed, by reason | `engine_mesh` 66, `no_mesh` 64, `instanced_without_instances` 24, `blueprint_denied` 8, `scale_out_of_range` 1 (the sky dome) |
| Not placed by class | 42 landscape components and 1 gizmo (terrain); 3 Blueprint classes not found in the tarball |
| Transform checks | 0 sheared matrices, 0 components attached to the actor root by default, 0 level transforms |
| Second stream | 21 meshes were needed by a Blueprint that comes after them in the tarball; a second decompression of the tarball read them |

**Sanity against the OpenDRIVE roads** (`data/raw/carla/Town05.xodr`, centrelines sampled every 2 m, independent Python reader of the package): placements span x -516..546 m, y -407..574 m, z -67..79 m; the road network spans x -271..202 m, y -200..199 m, so 69.9 % of the placements are inside the road box (the rest is foliage and the outer wall ring). Distance to the nearest road centreline: 27.7 % within 5 m, 60.4 % within 20 m, 77.9 % within 50 m, 96.6 % within 200 m, median 14.1 m. The 872 meshes from the buildings folder: 87.8 % within 30 m and all within 60 m of a road, only 0.3 % on a road (under 4 m). The 4 166 meshes at least 5 m high and 6 m wide (buildings by size, mixing trunks of the wall ring and tall props): 25.9 % within 30 m, 64.6 % within 120 m, 1.6 % on a road. **The overlap with roads is a plausibility check, not proof**: foliage and the outer wall ring are far from roads by design. The top-down plot (`target/tmp/an/placements_over_roads.png`) shows the street lights and walls following the carriageways and the buildings in the blocks between them; an assembled render of a 330 m window (`target/tmp/an/assembled_scene.png`, 5 013 placements, 2.3 million triangles) shows a coherent town with the asymmetric buildings upright and in their blocks.

**What the first runs found** (kept as the record): (1) the first full run stopped with `21 meshes placed by a level of the map were seen before that level and not read`, the ordering risk named at design time; it is now a second stream (`read_late`), with a fixture that puts the Blueprint last. (2) With both `Town05` and `Town05_Opt` the placements doubled (10 621 of about 12 000 coincide), hence `--levels`. (3) `verify` rejected 1 of 12 381 placements: the sky dome, at z -73 000 m with a scale of 10^6; it is now a typed skip. (4) 236 `no_mesh` skips on the samples turned out to be Blueprints whose parent class was missing from the sample; the full run has 64, the construction-script Blueprints.

## Art extractor, stage 4: vehicles (H3-10, built; LOCAL USE ONLY)

Owner decision, under their own responsibility: the 39 catalogue vehicles are extracted **complete**,
manufacturer emblems and designs included, for personal local use only. The trademarks are not covered
by the CARLA permission, so the exception is enforced by gates (flag, `data/raw/` only, package name,
manifest fields, CI check); see `docs/ART_PACKAGE.md`, "Vehicle package". The map package and its deny-list
are unchanged.

```
cargo run --release -p carla-art -- extract-vehicles data/raw/carla-content/20231108_c5101a5.tar.gz \
  --i-accept-local-only --out data/raw/carla-content/art/vehicles.carsymart \
  --mapping data/raw/carla-content/art/vehicles-mapping.json --cache data/raw/carla-content/art/vehicles-cache
cargo run --release -p carla-art -- verify data/raw/carla-content/art/vehicles.carsymart
cargo run --release -p carla-art -- export-vehicle data/raw/carla-content/art/vehicles.carsymart --out-dir target/tmp --id fire-truck
```

**Layout findings.** The vehicles exist twice: as a *skeletal* mesh (`SK_*`, a body skinned to `Vehicle_Base`
plus the bones `Wheel_Front_Left/Right`, `Wheel_Rear_Right/Left`, 17 sections for a typical car, all
data inline in the uncooked package) and as a *static* mesh of the whole parked car in one piece (same
triangles, no separable wheels, plus `SM_sc_*` collision). The Blueprints are small: the `VehicleMesh`
component names the skeletal mesh, `WheelSetups` names the wheel bones and which ones do not steer; the
Blueprint of a factory-spawned vehicle id is graph code, so the catalogue id -> Blueprint table is
editorial (`vehicle_table.rs`, validated by the bounding box). Two-wheelers use a rig with 15 bones
(`RearWheelGeo`, `FrontWheelGeo`, pedals, handlebars, seat) and physics bones `Wheel_*` without
vertices; one bicycle Blueprint does not reference its own rig (only the rider), so its rig is an explicit
override. The skeletal reader was reversed clean-room from the bytes (no GPL code).

**Real result** (pinned tarball, streamed once per run, 44 711 entries, 2 431 packages in scope): 39 of 39
vehicles (32 four-wheeled, 7 two-wheeled), 181 meshes (39 bodies and 142 wheels), 1 176 824 vertices,
1 423 654 triangles (39 152 952 bytes of blobs), 175 materials, 246 textures (741 889 019 bytes of PNG),
package 781 691 904 bytes, 515 slots of which 1 unresolved (1 material and 78 textures referenced but absent
from the tarball). Skips: none (the typed reasons are counted by `extract-vehicles`; an earlier build skipped
three cars whose wheel roles collapsed because a few seam triangles bridging a wheel and the body stretched
the wheel box, now kept with the body, 275 triangles in total, and one bicycle whose rig was not referenced
and whose width the width gate rejected, see below). `verify` passes; source SHA-256 `9287d628...eecba8b`.

**Size against the catalogue.** All 32 cars and the two-wheelers' lengths are within 1.0 %. Seven
two-wheelers are flagged (> 15 %) on width or height because their catalogue figures include the rider
and handlebars: city-bicycle -50.2 % width, cross-bicycle -32.9 % height, road-bicycle -35.8 % width and
-36.8 % height, scooter -22.3 %, cruiser -22.6 %, sport -24.6 %, supersport -18.2 % height. The gate
rejects a car when any axis deviates more than 50 %, a two-wheeler only on length. Wheelbase of the baked
wheels against the catalogue estimate: 20 of 39 within 5 %, 1 over 15 % (light cab-over truck, -17.2 %:
the catalogue value is an estimate and the truck has a long rear overhang).

**Wheels.** The wheel is separate geometry on its own bone; the baked pivot is the centre of the wheel
box, at most 11.5 cm from the bone (rim offset), and the roles are derived from the bone positions.
Dual rear wheels are not modelled by the rig (one bone per wheel).

**Determinism.** Two full extractions of the real tarball (and, on a reduced tarball of the vehicle folders,
three more) give byte-identical packages and mappings; the SHA-256 is in `docs/TEST_REPORT.md`.

**Godot side.** Done in H3-13: `docs/ART_PACKAGE.md`, "Godot loader for vehicles".
