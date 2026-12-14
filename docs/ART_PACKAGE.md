# Art package (`.carsymart`)

An optional package, separate from the map package (`.carsymmap`), that carries the art of one map: the **textures and materials** (stage 1), the **static meshes** (stage 2) and **where each mesh stands in the map** (the placements, stage 3, format version 3). Vehicles are not included (they have their own package, H3-10 and H3-13, see "Vehicle package"). The Godot app can show it (H3-12, "Godot loader"). The simulation, the server, the CLI and the MCP server never need it; only a presentation layer reads it, and a map works without it. It is made offline by `apps/carla-art` from the CARLA content tarball and is never committed: every package is `pending_verification` and `ships_in_distribution: false` until a person has reviewed it (`assets/assets-manifest.json`, record `carla-art-package-format`).

## Container

An uncompressed POSIX ustar archive, the same family as `.carsymmap` (`crates/sim-assets/src/archive.rs`). That reader accepts only the five fixed names of a map package, so the art package has its own reader and writer in `apps/carla-art/src/container.rs`. Rules:

- Regular files only, mode `0644`, owner and time zero, no pax or GNU headers, no directory entries.
- Names are `[A-Za-z0-9._-]`, not starting with a dot, with at most one `textures/` or `meshes/` prefix; less than 100 bytes. A name is never used as a file-system path by the reader.
- Entries are sorted by name and `MANIFEST.json` is **last**, so the manifest can list the hash of everything before it. Two runs over the same tarball give the same bytes.
- No compression, so nothing expands. The reader refuses unknown names, duplicates, bad checksums, trailing data, and entries or totals above its limits (128 MiB per entry, 2 GiB in total, 20 000 entries).

## Contents

| Entry | Meaning |
|---|---|
| `LICENSES` | Attribution ("CARLA Simulator, CVC/UAB, <https://carla.org>"), the declared licence (CC-BY-4.0), the statement that third-party content is not verified, and the licence file of the source tarball verbatim when it has one. No text of any authorization letter. |
| `materials.json` | `schema_version`, `materials[]` and `textures[]` (below). |
| `meshes.json` | `schema_version` and `meshes[]`: the slot table of every mesh (see "Meshes"). |
| `meshes/gNNNN.msh` | One compact blob per mesh (see "Mesh blobs"). |
| `placements.json` | `schema_version`, the frame convention, `levels[]` and `placements[]`: where each mesh instance stands (see "Placements"). |
| `textures/tNNNN.png` | The source PNG of each texture, byte for byte as stored in the content package (not re-encoded, not resized). Identical images are stored once. |
| `MANIFEST.json` | `schema_version` (3), `format: "carsymart"`, `stage` (`textures_materials_meshes_placements`), `map`, `source` (tarball name, SHA-256 and size), `licence`, `redistribution: "pending_verification"`, `ships_in_distribution: false`, `counts` (materials, textures, texture bytes, meshes, vertices, triangles, mesh bytes, placements), and `files[]` with `path`, `bytes` and `sha256` for every other entry. |

`materials.json`:

```json
{
  "schema_version": 1,
  "materials": [
    {
      "id": "m0001",
      "blend_mode": "opaque",
      "two_sided": false,
      "base_color_factor": [1.0, 1.0, 1.0, 1.0],
      "roughness": null,
      "metallic": null,
      "textures": { "base_color": "t0002", "normal": "t0003", "orm": "t0001" }
    }
  ],
  "textures": [
    { "id": "t0001", "file": "textures/t0001.png", "width": 1024, "height": 1024, "bytes": 56987, "sha256": "..." }
  ]
}
```

- `blend_mode` is `opaque`, `masked`, `translucent`, `additive`, `modulate` or `unknown`.
- Texture slots are `base_color`, `normal`, `orm` (ambient occlusion, roughness, metallic and emissive packed in one texture, as the CARLA master materials do), `emissive` and `opacity`. A slot that is absent is absent.
- `base_color_factor`, `roughness` and `metallic` are `null` when the material does not set them. Roughness and metallic are read only from parameters that are the factor itself; correction, contrast and intensity parameters are not carried.
- The expression graph is **not** evaluated. A CARLA material is almost always an instance of a few master materials, and its look is its texture, scalar and vector parameters over the master's defaults. The converter flattens an instance with its parent chain (the instance wins, depth at most 16) and maps parameter names to the fixed slots above by their words. A master's default emissive texture is not inherited by an instance.

## Meshes

**Format version.** `schema_version` is 3 in `MANIFEST.json`, `materials.json`, `meshes.json` and `placements.json`. Version 1 was the stage 1 package (textures and materials only) and version 2 added the meshes without placements. The format is unpublished and no package of version 1 or 2 was ever distributed, so there is **no migration**: `carla-art verify` stops on either with the typed error `package format version 2 is not supported (this tool reads version 3); extract the package again`, and the package is rebuilt from the tarball (a version 3 package holds everything a version 2 package held (the same mesh blobs byte for byte, the same materials and slot tables apart from the version number) plus `placements.json`).

`meshes.json`:

```json
{
  "schema_version": 2,
  "meshes": [
    {
      "id": "g0001",
      "file": "meshes/g0001.msh",
      "vertices": 523,
      "triangles": 972,
      "bytes": 21877,
      "sha256": "...",
      "bbox_min": [-9.12, -6.89, -0.07],
      "bbox_max": [8.09, 9.03, 8.78],
      "slots": ["m0003", "m0002", null, "m0003"]
    }
  ]
}
```

- `id`s are generated in the order of the source package paths; the mapping to the original package and tarball path is written next to the package by the converter (`--mapping`, `meshes[]`, with the original material package of every slot) and is never committed or packaged.
- **Slot table.** `slots[i]` is the id (`materials.json`) of the material of slot `i`, the polygon group `i` of the source. It is `null` when the slot has no extracted material: the material is denied by the deny-list, is not in the tarball, is an engine material, or the slot has no material at all. The number of unresolved slots is in the extraction report. A slot is tied to its material by the imported slot name, as the editor does (`StaticMaterials`, see "Mesh source layout").
- Only **level of detail 0** is stored. A package with more levels is counted (`meshes_multi_lod`) and the other levels are not parsed.
- Only **UV0** is stored. UV1 and UV2 (lightmap and detail sets) are not carried; tangents, vertex colours and edge flags are not either. A presentation layer computes tangents.

### Mesh blobs

`meshes/gNNNN.msh`, format `CSM1`, little-endian, no padding except where stated. The frame is the project frame: **metres, Z up, right-handed, counter-clockwise front faces** (the conversion from the editor's frame is in "Frame and units" below). Render vertices are unique `(position, normal, UV0)` tuples, so the flat-shaded source corners merge wherever they are identical; the triangles keep the winding of the source and their relative order but are **grouped by slot** (stable), so a slot is one contiguous index range.

| Offset | Field |
|---|---|
| 0 | magic `CSM1` |
| 4 | `u32` vertex count |
| 8 | `u32` index count (a multiple of 3) |
| 12 | `u8` index width: 2 when the vertex count is at most 65 536, else 4 |
| 13 | `u8` flags: bit 0 normals present, bit 1 UV0 present, no other bit |
| 14 | `u16` range count |
| 16 | `f32` x 3 bounding box minimum, then `f32` x 3 maximum (metres) |
| 40 | ranges: per range `u32` slot, `u32` first index, `u32` index count. Ranges are in index order, contiguous, and cover all indices |
| | positions: `f32` x 3 per vertex |
| | UV0 (if flagged): `f32` x 2 per vertex, origin at the top left as in the editor (tiling beyond 0..1 is kept) |
| | normals (if flagged): `i16` x 3 per vertex, snorm (`value / 32767`), already in the project frame; zero for a degenerate triangle. Zero padding to a multiple of 4 bytes follows |
| | indices: `u16` or `u32` per index, as the index width says |

The blob ends exactly after the indices (no trailing data). The size is about 26 bytes per vertex plus 2 or 4 bytes per index.

**Sanity gate** (`verify`, also run on every blob while the package is written): the blob decodes with its exact length; every index is below the vertex count; every slot of a range is below the slot count of the mesh; positions, normals and UVs are finite; the bounding box in the header equals the one of the positions; no axis spans or lies beyond 100 000 m; the numbers in `meshes.json` and in `MANIFEST.json` agree with the blob; every slot names a material of `materials.json` or is `null`. While extracting, a mesh that fails is dropped and counted by reason; `verify` reports all failing meshes with a summary by reason (it does not stop at the first).

**Typed skips.** A mesh is never lost silently. The extraction counts the meshes it could not read, by reason, and the local mapping lists each skipped mesh of the closure with its reason and the error text (`skipped_meshes`): `no_source` (a package with no source model, for example merged HLOD stubs or meshes that carry render data instead), `unsupported_layout` (an attribute type or layout the reader does not know, a polygon above 512 sides), `truncated_source`, `inconsistent_source` (an index or size that does not fit), `bad_bulk_data` (bad zlib or chunk container), `bad_package`, `bad_text`, `limit` (a count above the reader's limits), `too_large` (package above 256 MiB), `unencodable` (no triangles, a slot that does not exist, a non-finite UV or normal), `not_a_mesh`. Meshes the levels place that the deny-list excludes, or that are not in the tarball, are counted separately. Polygons with more than three sides are not an error: the editor either stores the triangulation or only the perimeter contour of each polygon, which is triangulated by ear clipping (winding kept; up to 512 sides); the number of meshes with such polygons is reported (`meshes_with_ngons`).

**Placements** are in their own entry, `placements.json` (next section): the package holds each mesh once, at its own origin, and a placement says where an instance of it stands in the map.

## Placements

`placements.json`, written by the same extraction (format version 3):

```json
{
  "schema_version": 3,
  "frame": "project frame: metres, Z up, right-handed. A placement maps a point p of the mesh blob to position + R(rotation) * (scale * p) ...",
  "levels": [ { "id": "l01", "placements": 766 } ],
  "placements": [
    {
      "mesh": "g0001", "level": "l01", "kind": "static_actor",
      "position": [10.0, -4.0, 0.5], "rotation": [0.0, 0.0, -0.707107, 0.707107], "scale": [2.0, 2.0, 2.0],
      "materials": ["m0003", null]
    }
  ]
}
```

- **Frame.** The project frame of the mesh blobs (metres, Z up, right-handed), which is also the frame of the OpenDRIVE road network (CARLA's conversion negates the editor's Y to get the `.xodr` Y, as the mesh frame does): a placement's `(x, y)` is directly comparable with the roads of the map package. A mesh point `p` goes to `position + R(rotation) * (scale * p)`: scale per axis first, then the rotation, then the translation. `rotation` is a unit quaternion `[x, y, z, w]` with `w >= 0` (a rotation about Z of +90 degrees in the editor, which turns the editor's X toward its Y, is a rotation of -90 degrees about Z here, because the Y axis was mirrored). A **negative scale component is a mirror** (the editor has actors with `RelativeScale3D (-1, 1, 1)`): the consumer must turn the triangle winding around for such an instance (Godot does this itself for a negative determinant). The numbers are rounded to 0.1 mm (position) and 6 decimals (rotation, scale), so two runs give the same bytes.
- `mesh` is an id of `meshes.json`; `level` an id of `levels[]` (generated, `l01`, `l02`, ...; the original level names are only in the local mapping); `kind` is `static_actor` (a mesh component of a static mesh actor), `instanced` (an instance of an instanced mesh component of an ordinary actor), `blueprint` (a mesh component, plain or instanced, of a Blueprint actor) or `foliage` (an instance of the foliage actor).
- `materials`, only when present: the material id (`materials.json`) of each slot that the component overrides (`OverrideMaterials`), `null` where the slot keeps the mesh's own material or the override material was not extracted. The material closure of the package includes these overrides.
- Placements are in a fixed order: levels by package name, components by export index, instances in stored order. A mesh that is not in the package (denied, not in the tarball, or unreadable) drops its placements, and they are counted.

**How a placement is found** (`level.rs`, `blueprint.rs`, `placement.rs`, `xform.rs`; clean-room, from the bytes of the levels):

1. A level is read whole: the actors (exports whose owner is the level) and their components (exports whose class ends in `Component`) with the tagged properties that place them: `StaticMesh`, `RelativeLocation`, `RelativeRotation` (a `FRotator`: pitch, yaw, roll in degrees), `RelativeScale3D`, `AttachParent` and `OverrideMaterials`. `Vector`, `Rotator` and `Quat` structs are decoded by the property reader (32-bit or 64-bit floats, by size).
2. **World transform.** A component's transform is scale, then rotation, then translation, composed child first up its `AttachParent` chain to the root component of the actor (`world = relative * parent`, editor row-vector matrices, so a non-uniform scale under a rotation is exact, not approximated). Only after the whole chain is composed is the result converted once to the project frame, by conjugating the matrix with the Y mirror (and centimetres to metres). A matrix that shears is kept as the closest rotation and scale and counted (`sheared`).
3. **Instanced components** (`InstancedStaticMeshComponent`, `HierarchicalInstancedStaticMeshComponent`, the foliage component): after the tagged properties, the export holds 12 bytes, the element size (64), the count and one `FMatrix` of 16 `f32` per instance (rows: the three scaled axes, then the translation). Each instance is `instance * component world`. Any other layout, a count above 1 048 576, a truncated bulk or a matrix that is not affine or not finite is a typed skip (`instance_layout`, `instance_limit`, `instance_truncated`, `instance_matrix`).
4. **Blueprint actors.** The class of the actor is an import of a Blueprint package. The pass reads the component templates of every non-denied Blueprint package (`BlueprintGeneratedClass`; the components named `*_GEN_VARIABLE`, the simple construction script nodes and the parent class). A component that a level does not override takes the template's mesh, relative transform and material overrides, field by field, looking first in the actor's class and then in its parent classes (the inheritable component handler of a child class holds only the changed fields). The meshes of the templates of every class a level places join the closure of the map, so their geometry is read. The attachment is the level component's `AttachParent`; if the level does not say, the template's attachment, then the simple construction script's, then the root of the actor.
5. **Levels.** CARLA ships Town05 twice: the streaming levels of `Town05_Opt` (buildings, props, walls, layout, foliage, ... in separate sublevels) and the unified `Town05` level, which holds nearly the same actors (about 10 600 of the roughly 12 000 placements of each coincide). Placing both would put every mesh there twice, so only one set is placed: `--levels streaming` (default, the `Town05_Opt` levels, which also keep the layers separate for a loader), `--levels full` (the unified level), or `--levels all` (both, duplicated). The meshes of every level stay in the package whichever set is placed. No streaming level of Town05 carries a transform (counted: `level_transforms`), so the sublevels share the world frame.

**Typed skips** (all counted, none silent): `no_mesh` (the component names no mesh, even through its template: a pure scene component or a mesh set by a construction script), `engine_mesh` (a mesh from the engine's content, such as a cube), `blueprint_not_found` and `blueprint_denied` (the class package is not in the tarball or is excluded by the deny-list), `generated_by_construction_script` (an instanced component of a Blueprint with no stored instances: a spline or a row generated when the actor is spawned), `instanced_without_instances`, `attach_cycle`, `attach_outside_level`, `component_without_actor`, `hlod_proxy`, `bad_transform` (a non-finite or zero-length axis), `scale_out_of_range` (a scale above 1 000 or below 0.001 per axis: the sky dome, scaled a million times), `unreadable_export`, and the four instance layout reasons above. Landscape components are counted by class and not placed (terrain is not a static mesh). Placements whose mesh is not in the package are dropped with their own reasons: `mesh_denied`, `mesh_not_in_tarball`, `mesh_skipped_<reason>` (the mesh was read but could not be packed), `mesh_rejected` (the sanity gate).

**Sanity gate** (`verify`): `placements.json` parses; every `mesh` is a mesh id and every `level` a level id; the `kind` is one of the four; every number is finite; each position coordinate is within 100 000 m; each scale component has an absolute value between 0.001 and 1 000; the rotation has unit length (1e-4); every material id exists; the count in `MANIFEST.json` and the count of each level agree. Failures are summarised by reason, as for the meshes.

**Order of the stream.** The levels come before the meshes in the pinned tarball, and the Blueprint packages that the levels place come before some meshes and after others. A mesh that a level or Blueprint places but that was seen first was not read; `extract` then makes **one second stream** of the tarball (decompress and skip) that reads only those meshes, checks that the tarball hash is the same, and ends with the same package a single stream would give. The count is in the report (`meshes read by the second stream`). `--all-meshes` reads every mesh in the first stream instead.

## Names and provenance

Everything inside the package has a **generated name** (`m0001`, `t0001`): no original asset name, authoring path, source file name or GUID, and no parameter name. The mapping from generated ids to original package paths and tarball paths is written next to the package by the converter (`--mapping`), under `data/raw/` (git-ignored), and is never committed or packaged. A reviewer works from that mapping and from the tarball inventory.

## Deny-list

`apps/carla-art/src/deny.rs` keeps out, before anything is read:

- everything under a vehicle, bicycle, motorcycle, bus, truck, car or pedestrian folder (vehicles are excluded entirely; they are the last item of H3-9);
- any file the inventory hints flag (`vehicle_brand`);
- any path or name with a maker or model word (the `BRANDS` list of `crates/sim-assets/tests/catalogue.rs`; a test checks the two lists are equal) or a logo, licence-plate, billboard, poster, advert, banner or sticker word, split at punctuation and camel case (words of six letters or more are also searched as substrings).

The list errs on the side of excluding too much (for example `micro` also removes a skin "micro normal" texture). After the package is assembled the same check runs over every generated name and text (file names, `MANIFEST.json`, `materials.json`, `LICENSES`) and **fails the build** if a denied word is found; `carla-art verify` repeats it on a finished file. A material that is denied is dropped; a denied texture is dropped from the material that referenced it; both are counted in the report.

## The Town05 subset

The converter takes the closure of the map, not a folder:

1. every `.umap` whose path names the map (the sublevels of `Town05_Opt`) contributes the static meshes it places (their import tables);
2. every package whose path names the map is also a seed;
3. each seed mesh contributes its geometry (level of detail 0) and the materials it uses; a seed material or texture is taken as it is;
4. each material is flattened with its parent chain (the parents are not emitted as materials of their own), and the textures it binds are the textures of the package.

References outside the content (the engine's own materials) and references to packages that are not in the tarball are counted, not followed.

## How it is made

```text
cargo build --release -p carla-art
target/release/carla-art extract data/raw/carla-content/20231108_c5101a5.tar.gz \
    --out data/raw/carla-content/art/town05.carsymart \
    --mapping data/raw/carla-content/art/town05-mapping.json \
    --cache data/raw/carla-content/art/cache
target/release/carla-art verify data/raw/carla-content/art/town05.carsymart
# dev helper: read meshes back from the package and write OBJ files for a visual check
target/release/carla-art export-mesh data/raw/carla-content/art/town05.carsymart \
    --out-dir target/tmp/meshes --id g0001 --id g0042
```

`export-mesh` verifies the package first, then writes one `<id>.obj` per mesh (metres, Z up, `vt` flipped to the OBJ origin, one `usemtl <material id>` per slot range); file names are the generated ids, never taken from the package. It is for a quick look only and is not part of any package.

`extract` reads the tarball **once** through the system `gzip -dc` (Linux only, as `carla-inventory`; no network, no new dependency) and hashes the compressed stream as it goes. The closure of the map is only known when the stream has ended, so every non-denied texture's source PNG is spilled to a cache directory during the pass (bounded: 24 GiB, then a typed error) and the cache is emptied at the end. The geometry of a static mesh is read only when its path names the map or a level already listed it. The 11 levels of Town05 come before the meshes in the pinned tarball, so the pass reads about the 1 700 meshes of the closure and skips the other 31 000 without reading them; if a level ever came after a mesh it places, the pass ends with the typed error `N meshes placed by a level of the map were seen before that level and not read; run again with --all-meshes` (never a silent loss), and `--all-meshes` reads the geometry of every non-denied mesh. The packed blobs are spilled to the cache like the textures (bounded: 8 GiB, then a typed error). `--max-texture-mib` (default 4096) caps the PNG bytes of the package: more is a typed error, never a silent cut. `probe <file.uasset>` prints what the reader finds in one package.

## What the readers do with Unreal packages

The CARLA content is **uncooked** (editor packages: legacy header, `FileVersionUE4` 518 and 522, inline data). `apps/carla-art` has its own bounds-checked readers because the dependency allowlist of `tests/architecture` has no compression, image or Unreal crate:

- `uasset.rs`: the summary, the name, import and export tables and tagged properties (bool, int, float, name, object, string, linear colour, structs, arrays). Every count is bounded, every read is checked, a struct with its own binary form is skipped by size instead of failing the package.
- `texture.rs`: the `Texture2D` export says (`Source.bPNGCompressed`) whether the editor source is a PNG. The bulk data after the exports is either the PNG itself or Unreal's chunked zlib container (tag, chunk size, totals, a table of chunk sizes, then one zlib stream per chunk). The PNG is accepted only when its structure and every CRC are valid and its size equals the declared one. Textures whose source is not a PNG (raw 16-bit height maps, for example) are skipped and counted.
- `inflate.rs`: zlib/DEFLATE with a hard output limit and Adler-32 check. `png.rs`: signature, chunks and CRC-32 up to `IEND`; pixels are never decoded.
- `material.rs`: the parent, the texture parameters, the scalar and vector parameters of a `MaterialInstanceConstant`, and the parameter expressions of a `Material`.

CUE4Parse was not used: it cannot read uncooked textures (see `docs/CARLA_IMPORT.md`), and a C# oracle is not needed for the few fields read here. No GPL code (FModel) is linked or copied.

## Limits and open points

- Textures are **not resized or re-encoded** (no image library is allowed in the workspace); the package keeps the editor sources, so it is large. Resizing to a budget (for example 1024 px, KTX2 or WebP) needs either an allowlisted image crate or an own PNG encoder and is left for later.
- Textures that are not PNG sources are skipped; the counts are in the extraction report (`docs/CARLA_IMPORT.md`).
- The material model has no shader: roughness and metallic factors are rarely set because the instances use the packed `orm` texture.
- Whether a given texture was made by CARLA cannot be decided here: the packages carry no author. The deny-list is a heuristic on names, not a legal finding.
- Meshes are level of detail 0 and UV0 only, the geometry of the editor source (no engine processing); skinned meshes, landscape, foliage instances, splines, HLOD and Blueprint-built actors are not meshes of this package, and no placement is stored (see "Placements (design note)").
- A mesh whose shape is a logo under a harmless name is not detectable by the deny-list (names only).

**Placements, what is not covered** (each is a counted skip, so a loader can see how much is missing):

- Blueprint actors whose components are added by a construction script (`K2Node_AddComponent`, as in `MultipleFloorBuilding`) and spline-generated meshes without instance data are not placed (`no_mesh`, `generated_by_construction_script`): the script is not executed.
- Landscape (terrain) components are counted and not placed; terrain is not a static mesh. The loader needs its own ground.
- Foliage placements are in the package as the kind `foliage` (5 277 on the pinned tarball) with their own instances; the foliage type's own cull distances, wind and density settings are not read.
- Mesh LOD 0 only, as before. The sublevel streaming transform is assumed identity (none of the ten levels has one; the count is reported and a non-identity transform would be a typed skip to add).
- The unified `Town05` level is not placed by default (see "Levels"); `--levels all` duplicates every mesh.
- Mesh instances that overlap each other were not removed: placements are what the editor holds. Two components of the same actor commonly share a position.

## Godot loader

H3-12. `apps/godot-project/art_loader.gd` draws the placed meshes of a package over the road of the simulation, with `crates/godot-bridge/src/art/` (the reader) behind it. **Presentation only**: the simulation, the server, the CLI and the MCP server never see it, the art meshes have **no collision** (the road stays the drivable surface and the only thing the car touches), and nothing is drawn unless the player asks for it.

**Where the work is (and why).** The container, the JSON tables, the blobs, the transform maths and the grouping are in Rust (`crates/godot-bridge/src/art/`, class `ArtPackage` in `art_bridge.rs`); the scene work (meshes, materials, textures, nodes) is GDScript. Rust because the work is bulk binary decoding with bounded allocations and typed errors that unit-test without Godot, because GDScript decodes about 474 000 snorm vertices and 12 380 matrices far too slowly, and because the reader can reuse the container rules of this document. No new crate: `serde`, `serde_json`, `sha2` and `thiserror` were already in the allowlist (`godot-bridge` is the presentation crate; its dependencies are checked by `tests/architecture` like the rest). The reader is its own copy of the format rules (a presentation crate must not depend on the offline tool `apps/carla-art`), and `tests/art_real.rs` checks it against the real package. It opens the index (about 2 000 headers, no data) and the JSON tables in tens of milliseconds, checks size and SHA-256 of every table and every mesh blob it reads against `MANIFEST.json`, and reads a blob only when a mesh is built. Textures are not decoded by Rust: Rust says where the PNG is (offset and size) and worker threads read and decode it.

**Typed errors, bounds.** Every failure is a Dictionary `{ok: false, error}` for the menu (container damage, an old format version, a hash that does not match, a mesh that does not decode, an unknown id), never a panic and never an error log when there is no package. Limits are those of the writer's reader (128 MiB per entry, 2 GiB, 20 000 entries) plus 4 194 304 vertices and 12 582 912 indices per blob; counts are checked against the bytes that are there before anything is allocated. Hand-built fixtures (no CARLA byte) cut and flip every byte of an archive and a blob in `crates/godot-bridge/src/art/tests.rs`.

**Frames.** A mesh point `p` becomes `position + R * (scale * p)` in the project frame. The vertices are converted once to Godot's frame (`(x, y, z) -> (x, z, -y)`, `frame.rs`), so the instance matrix is the same transform conjugated by that rotation: position and quaternion vector part converted like any vector, the scale of Y and Z swapped. It is written as the 12 floats of a `MultiMesh` buffer. A negative scale determinant is a mirror: Godot draws clockwise faces and the blobs hold counter-clockwise ones, so every mesh is turned around once, and the instances that mirror (separate groups) keep the stored winding, which their own mirror turns around. A test (`winding_is_clockwise_for_godot_and_flips_back_under_a_mirror`) draws a tetrahedron through the matrices and checks every face is front-facing in both cases.

**Normal maps.** Unreal normal maps point green toward increasing V (down the image); Godot's point up. No pixel is changed: Rust computes tangents per surface (along U, orthogonalised, `w` chosen so that Godot's binormal `cross(normal, tangent) * w` points toward increasing V, and turned around for mirrored instances) and the test `tangents_follow_u_and_the_binormal_follows_v_even_when_mirrored` checks it through rotations and mirrors.

**Instancing.** Placements are grouped by (mesh, mirrored, material overrides, 128 m cell). Each group is one `MultiMeshInstance3D` over an `ArrayMesh` that is shared by all its cells, one surface per material slot, so 12 380 placements are about 2 300 groups instead of 12 380 nodes, and a far cell can be culled. Nearer groups are built first. With the whole map the 1 676 meshes are 474 197 vertices and 432 431 triangles, and the 12 380 placements add up to **10.8 million triangles**, so a radius matters.

**Materials.** `blend_mode` maps to alpha-scissor (`masked`), alpha blend, add or multiply; `two_sided` to no culling; `base_color_factor`, `roughness` and `metallic` to the material. A slot with `null` material (or an id the package does not describe) is **neutral grey** (0.62). At full quality a material with an `orm` texture is an `ORMMaterial3D` (ambient occlusion, roughness and metallic in R, G and B, as the CARLA master materials pack them), otherwise a `StandardMaterial3D`; `normal` and `emissive` textures are assigned too. `opacity` textures are not used (three materials of the package have one). The expression graph is not evaluated, so what a master material derives from its parameters (tints, snow or dirt blends, vertex colours) is not reproduced: some surfaces look lighter or flatter than in the CARLA editor.

**Textures and memory.** PNGs are read lazily, only for the materials that are drawn, on at most four plain `Thread`s (not the engine's pool: compressing an image splits its work over that pool and a pool task that waits for it could stall) at low priority. Each is decoded, shrunk to the quality's longest side (trilinear, from the mipmaps), given mipmaps, block-compressed (S3TC; when a build cannot, the image stays as it is) and turned into a texture on the main thread, a few per frame, then assigned to every material that waits for it: a surface shows its flat colour until its texture arrives. A budget of decoded texture memory per quality stops further textures (they stay flat and are counted as skipped).

**Never freezing.** `step()` is called every frame with a budget of 5 ms: it collects finished textures, builds groups (each group is one mesh, one `MultiMesh`) and starts decoders. The first frame after the drive starts (the engine builds the stage) is slow with or without art; the loader adds no frame of its own above its biggest single mesh (a 36 000 vertex mesh with 18 slots, the worst case of Town05).

| Quality | Radius around the spawn point | Longest texture side | Texture slots | Texture budget | Shadows from art |
|---|---|---|---|---|---|
| Desactivado (`off`) | none | | | | |
| Bajo (`low`) | 150 m | 256 | base colour | 64 MiB | no |
| Completo (`full`) | 400 m | 1 024 | base colour, normal, ORM, emissive | 256 MiB | yes |

`CARSYM_ART_RADIUS` overrides the radius in metres (0 or less: the whole map) and `CARSYM_ART_THREADS` the number of decoders; both are for measuring.

**Ground.** The package has no terrain (landscape is counted and not placed). While the art is shown, the loader hides the simulation's ground and draws a plain flat ground of its own at the same height, 1 500 m beyond the placements on every side. The simulation's ground is still what the physics has. **Road flicker.** The package's own road and pavement meshes lie at the height of the road of the simulation; the simulation's road is drawn 5 cm lower (`grow_amount` of its materials, only while the art is shown) so that the two do not fight. Nothing but the drawing moves.

**How to run it.**

1. Make the package (see "How it is made") or put it where the game looks for it, in this order: the environment variable `CARSYM_ART_PACKAGE` (one path; when it is set and the file is missing, there is no art and no fallback), the command line `godot --path apps/godot-project -- --art-package=PATH`, `$CARSYM_DATA_DIR/art/<map id>.carsymart` (default `~/.local/share/carsym/art/`), and, in a checkout, `data/raw/carla-content/art/<map id>.carsymart`.
2. Run the game (`godot --path apps/godot-project`) with `ci/build-godot-bridge.sh debug linux` done, pick the map `town05` (install `assets/maps/town05/town05.carsymmap` if it is not there) and, under "Arte de Town05 (experimental)", **Bajo** or **Completo**; then **Conducir**. The option does not exist when there is no package for the selected map. A package of another map than the one chosen is logged (`WARNING: Arte no disponible...`) and the drive goes on without art. Replays never show art. **Nothing about the art, its credits or its notices is drawn while driving**: the drive HUD stays the speed line (plus the traffic line and the core's refusals, see below). The acknowledgement and the notice live in the "Créditos" screen of the menu and in one log line when the art loads.
3. Escape to the menu (during or after the load) stops and frees everything.

**Loading screen (H3-12b).** When the art is on, a full-screen opaque screen (its own `CanvasLayer`, above the HUD and the menu) hides the world until the art is ready: the map name, a progress bar, "Cargando arte de Town05… 37 %" and a Cancel button (Esc or the gamepad Back do the same). Nothing else is on it (no credits, no notices). While it is up the simulation is not stepped and no input reaches it (`bridge.frame` is not called), so nothing moves unseen and a recording made with art is the same bytes as one made without (`tests/art_loading.gd` compares both). "Ready" means: **every mesh group is built and the textures of every group whose cell centre is within 120 m of the spawn point (`NEAR_RADIUS`) are decoded and applied**; the rest of the textures keep streaming after the screen goes away (the HUD does not show it; `art.progress()` and `art.is_done()` still tell). `ready_progress()` is groups built plus near textures arrived over the same total, never goes down and is 1 only when ready. While the screen is up the loader gets a bigger budget (30 ms per frame instead of 5, `LOADING_BUDGET_MS`) and goes back to 5 ms when it is ready. The time on the screen is bound by texture decoding on the workers, not by the main-thread budget (5 or 30 ms gave the same time within the noise of this machine), and more than four decoders did not help (see the measurements). **Safety:** no progress for 30 s (`LOADING_STALL_MS`) or 180 s in all (`LOADING_TIMEOUT_MS`; `CARSYM_ART_STALL_S` and `CARSYM_ART_TIMEOUT_S` override them) drops the art, starts the world again without it (nothing had moved), shows "La carga del arte no avanza; se conduce sin arte." on the screen for three seconds and logs a warning: the screen never stays up for ever. Without art (quality off, no package, a replay) none of this exists and the drive starts as before.

**Leaving the art (the "Object is locked and can't be freed" error).** Root cause: the texture decoders were threads started with `_decode.bind(job)`, a method of the loader node, and a thread that runs a method of an object keeps that object locked while the call lasts; going back to the menu while decoders were running (during the load, or just after it, while the last ones finished) made `_art.free()` fail, leaving the node and the threads alive. Fix: the threads run `ArtLoader.Worker.decode`, a `RefCounted` that owns everything they share (path, mutex, results, a `cancelled` flag), so the node is never on a thread's stack; `cancel()` flags the worker, joins the threads (they check the flag between the steps of a texture: 0.1 to 0.9 ms with the fixture, 0.2 to 0.6 s with the real package at full quality in the middle of a load) and drops what they made; `_exit_tree` calls it; the game's `_clear_art` calls `cancel()`, takes the node out of the tree and `queue_free()`s it, never `free()` from inside a callback. `tests/art_loading.gd` reproduces it (six loaders freed with decoders running, Esc and Cancel in the middle of a load, Esc right after it ended, the real package when present) and asserts that the node is really freed, no thread is left and no objects leak; the old code fails it (and prints the engine error).

**The drive HUD.** While driving the HUD is one line: speed, gear, collisions (or the replay state); then only what must be said: the saved-recording note, the core's refusals, and, with traffic on, one line (vehicles and that the signal plans are synthetic). F1 shows the help and the full traffic lines (signal counts, time of day, demand). Removed from the default HUD: the three help lines, the art lines (credit, "pending verification", the loader status, "Arte no disponible"), the "Tráfico: desactivado" line and the long traffic and demand lines.

**Credits.** The menu has a "Créditos" button (`credits_screen.gd`; Esc or Back closes it): CARLA Simulator, CVC/UAB (<https://carla.org>), OpenStreetMap contributors (ODbL), other third-party notices and the note that the CARLA art is local only and pending verification. The text is one place, `apps/godot-project/credits.gd`, which the loader also uses for its log line; `tests/credits.gd` checks that the screen opens and closes, that nothing of it is in the menu body, the HUD or the loading screen, and that `docs/DATA_LICENSES.md` and `docs/THIRD_PARTY_NOTICES.md` carry the same names and links.

**Never in a distribution.** The package is read from outside the project at run time and is never copied into it. `ci/check-assets-manifest.sh` (run by `ci/check.sh` and `ci/package-linux.sh`) fails if `/data/raw/` is not git-ignored, if the export preset stops excluding `*.carsymart`, if a link or a `.carsymart` appears inside `apps/godot-project` (the only tree `ci/package-linux.sh` exports), or if the packaging script names `data/raw` or loses its file-name filter on `carla` and `town`; each has a negative test in `tests/assets-manifest`. The release build never contains art, and the loader script only reads a package that the player's machine has.

**Tests.** `crates/godot-bridge/src/art/tests.rs` (reader, corruption, transform maths, winding, tangents, grouping: Rust, hand-built fixtures); `crates/godot-bridge/tests/art_real.rs` and `apps/godot-project/tests/art_real.gd` (the real package, `SKIPPED` without it); `apps/godot-project/tests/art_smoke.gd` (headless, against a synthetic package built in the test by `art_fixture.gd`: reader errors, placement buffers, mirror, material slots, qualities, budget, radius, menu, no collision, the missing-package case); `tests/art_loading.gd` and `tests/credits.gd` (H3-12b: leaving the art while it loads, the loading screen, cancel, fallback, determinism, the credits screen; `art_loading.gd` also measures the real package); `apps/godot-project/tests/art_shot.gd` (screenshots and frame times with a real renderer, `xvfb-run` is enough). Headless Godot uses a dummy renderer that keeps no instance data, so the headless tests read back what the loader handed to the renderer.

**Measured.** See `docs/TEST_REPORT.md` ("Godot: arte de Town05").

**Known limits.** No collision from art; no LOD (level of detail 0 only, as in the package); no terrain; no vehicles in this package (see "Godot loader for vehicles"); materials are the stage 1 slot model, not CARLA's shaders; the whole map at full quality is about 10.8 million triangles and is not what the quality levels draw; instances overlap as the editor placed them; the art is not streamed (what is in the radius at spawn time is what there is; a reset keeps it, the menu frees it).

## Vehicle package (`vehicles*.carsymart`, local use only)

A second package kind holds the CARLA vehicles **complete**: body, separate wheels, glass, lights and
interior as mesh sections, with their materials and textures, and **without removing any emblem or
design of the manufacturers**. This is a deliberate exception to the deny-list above, decided by the
owner under their own responsibility for personal local use only. The map package is untouched
(same bytes, no `kind` field, schema 3, the deny-list unchanged and still enforced on it).

### Containment (hard gates, not only documentation)

* `carla-art extract-vehicles` needs `--i-accept-local-only`; without it the command stops. `--help`
  explains why.
* Every output path (package, mapping, cache) must be below a `data/raw/` directory (git-ignored) and
  free of `..`; the package file name must match `vehicles*.carsymart` (`check_local_path`,
  `check_package_name`).
* The manifest says `kind: "vehicles"`, `schema_version: 4`, `redistribution: "restricted"`,
  `ships_in_distribution: false`, `third_party_content: "yes_trademarks"`,
  `licence_scope: "local_use_only"`; `verify` fails on any other value. `LICENSES` states: local use
  only; the trademarks and designs of the manufacturers are **not** covered by the CARLA permission;
  not for redistribution.
* `ci/check-assets-manifest.py` fails if a `vehicles*.carsymart` file exists anywhere outside
  `data/raw/` (an export directory, `apps/godot-project`, `dist/`...), if an export preset includes it
  or if `ci/package-linux.sh` names it. `assets/assets-manifest.json` has the record
  `carla-vehicle-art-local-only` (`restricted`, not shipped, `yes_trademarks`); a record with
  `yes_trademarks` must be restricted and not shipped.
* The mapping original name -> generated id lives only in `data/raw/.../vehicles-mapping.json`.
  Inside the package every name is generated (`vNNNN` meshes, `mNNNN` materials, `tNNNN` textures);
  vehicles are keyed by catalogue id (`assets/vehicles/carla-vehicles.json`).
* The deny-word check runs on file names, `MANIFEST.json`, `materials.json`, `meshes.json` and
  `LICENSES`. `vehicles.json` is not scanned because catalogue ids such as `fire-truck` would trip the
  substring list; it holds only catalogue ids, roles and numbers.

### Files

`vehicles.json` (one record per vehicle), `meshes.json` (blob table: id, file, vertices, triangles,
bytes, slot -> material id), `meshes/vNNNN.msh` (the same CSM1 blob as the map package),
`materials.json`, `textures/tNNNN.png` (the source PNG bytes, untouched), `LICENSES`, `MANIFEST.json`
(SHA-256 and size of every file, SHA-256 and size of the source tarball, counts).

### Vehicle record

```
id, wheel_count (2|4), body (mesh id), size_m [L,W,H], catalogue_size_m, deviation_pct [L,W,H],
flagged (any axis > 15 %), wheelbase_m, track_m (null for two wheels),
wheels: [{ wheel: FL|FR|RL|RR (F|R for two wheels), mesh, position [x,y,z] m, radius_m, width_m, steered }]
```

### Frame and scale

Metres, X forward, Y left, Z up (right-handed), counter-clockwise front faces, the same convention as
the map package. The origin is the centre of the bounding box of the whole vehicle (body and wheels at
the reference pose), so the tyre contact plane is at `z = -H/2` for a car. The body mesh is in that
frame. Each wheel mesh is centred on its own pivot (the centre of its bounding box); `position` is that
pivot in the body frame. The spin axis is the body Y axis; steering turns about the vertical axis
through the pivot. No scale is needed (the data is already metres). `steered` is true for front wheels
unless the Blueprint disables steering for that bone.

### How the geometry is read (clean-room)

CARLA vehicles are **skeletal** meshes (a body skinned to a `Vehicle_Base` bone plus one bone per
wheel; two-wheelers use a hierarchy with `*WheelGeo` bones), alongside a separate **static** mesh of a
whole parked car with no separable wheels. The extractor therefore reads the skeletal mesh: materials
(48-byte records), bones (name, parent), the reference pose (40 bytes per bone), LOD 0 sections (124
byte vertices: position, tangents, normal, UV sets, colour, up to 12 bone slots and weights) and the
index buffer; see `apps/carla-art/src/skeletal.rs` (bounds-checked cursor, typed errors, limits
of 1024 bones/sections, 4 Mi vertices). Each vertex follows its heaviest bone through the section's bone
map; a triangle belongs to a wheel only when all three corners follow the same wheel bone (bones whose
name contains "wheel" and that own geometry); the rest, including the few seam triangles, stays with the
body. Wheels are therefore baked at the reference pose: no animation is evaluated. Roles come from the
bone positions (front if x is above the mean of the wheels, left if the editor Y is below the mean; the
editor's Y points right). A winding gate compares the geometric normal with the stored normals
(>= 90 % agreement keeps the order, <= 10 % flips it, otherwise `winding` skip).

### Gates

At extraction: every vehicle needs a body, 2 or 4 wheels with distinct roles, a consistent winding and a
size within 50 % of the catalogue (all axes for cars; only the length for two-wheelers, whose catalogue
width and height are estimates that include the rider); deviations over 15 % are flagged, not hidden.
Every skip is typed and counted in the report (`no_mesh_reference`, `mesh_not_in_tarball`,
`wheel_roles`, `wheel_count`, `no_body`, `bbox_mismatch`, `winding`). At `verify`: the container, every
SHA-256, every PNG, every blob (`PackedMesh::sanity`), and per vehicle: body and wheel meshes exist and
are each used once, roles distinct and allowed for the wheel count, finite numbers in range, the stored
deviation equal to the recomputed one and within the gate. `carla-art export-vehicle <pkg> --out-dir <dir>
--id <catalogue id>` writes an OBJ assembled from the package (wheels at their pivots) for a visual check.

### Godot loader for vehicles (H3-13)

Presentation only, like the map art: the simulation, the server, the CLI and the MCP server never see it, the models have no collision, and nothing is drawn unless the player asks (menu option "Arte de vehículos (experimental)", Desactivado / Bajo / Completo, off by default, only offered when a package is found). The reader is the same Rust class as the map art (`ArtPackage`, `crates/godot-bridge/src/art/package.rs`): `open` accepts schema 3 (a map package) or schema 4 with `kind: "vehicles"` (every other combination is a typed error), reads `vehicles.json` instead of `placements.json`, checks it (meshes exist and serve one part each, roles fit the wheel count, numbers finite and in range) and `vehicles()` returns each vehicle in Godot's frame (`(x, y, z) -> (x, z, -y)`: +X forward, +Y up, -Z left; `size` is length, height, width). Blobs, materials and textures go through the calls of the map art. No new dependency.

**Where the package is.** `CARSYM_VEHICLE_ART_PACKAGE` (one path; when set and missing there is no vehicle art and no fallback), `godot --path apps/godot-project -- --vehicle-art-package=PATH`, then in `$CARSYM_DATA_DIR/art/` (default `~/.local/share/carsym/art/`) and in a checkout `data/raw/carla-content/art/`: `vehicles.carsymart`, else the largest `vehicles*.carsymart` of that folder that is not a `dev` sample. It is read from outside the project and never copied into it; `export_presets.cfg` excludes `*.carsymart` and `ci/check-assets-manifest.py` keeps failing on a `vehicles*.carsymart` anywhere but `data/raw/` (unchanged).

**The loader** (`vehicle_art.gd`) extends the map loader, so it reuses its decoders, material model, texture threads (including `CARSYM_ART_SWAP_RB`), frame budget and the contract the loading screen waits on (`is_ready`, `ready_progress`, `stats`, `frame_budget_ms`). The unit is a vehicle model built on request: the player's vehicle and, with traffic, a palette of six four-wheeled models spread over the lengths of the package. A model is one body `ArrayMesh` and one `ArrayMesh` per wheel (one surface per material slot), built once and **shared**: the player's car, every other car of that model and the traffic `MultiMesh`es hold the same resources, nothing is duplicated per vehicle. A slot with no material, or one the package does not describe, is the neutral grey of the map art. The loading screen is the existing one ("Cargando vehículos de ...") and goes up whenever new models are needed (a drive, switching traffic on); it chains after the map art and the city. A stalled or failed load drops the vehicle art, drives with boxes and says so once on the screen and in the log; a package that is absent, damaged or of the wrong kind leaves the boxes without noise. Replays never show it. The credit and notice are logged (and in the credits screen); the interface never names a maker, and the notice says that manufacturers' marks and designs are not covered by the CARLA permission.

**Which model.** The player's vehicle uses the model of its catalogue id when the package has it (it keys the vehicles); a hand-picked vehicle (`sedan`, `compact`, `van`) and every traffic vehicle take the four-wheeled model closest in size (length and width for traffic, plus height for the player), spread by the vehicle id among models within a few percent of the best fit, so one size is not one model. Models are not scaled.

**Player's car** (`car.gd`). The model stands at the car's origin, lowered or raised so that its lowest tyre point is where the simulation's tyres touch; the box chassis, cabin and tyres are hidden. Each wheel is a pivot at its position (it steers: `steer_angle` of the frame, front wheels only whatever `steered` says), a spin node (it rolls about the lateral axis by minus the distance driven along the car's forward direction over the wheel radius, so a reset is not rolling) and its mesh. The interior view puts the eyes of the driver inside the model (behind the front axle, to the left) and hides the box interior.

**Traffic** (`traffic.gd`). The core reports position, yaw, length and width, not wheel state, so the wheel angles are read off the motion between frames (distance along the heading, yaw change per distance gives the steering angle from the wheelbase, limited to 0.6 rad): pure drawing, nothing feeds back. Bodies are drawn within 120 m of the player and wheels within 90 m (a body is 35 000 triangles on average, 5 000 per wheel; the vehicles have one level of detail), with one `MultiMesh` per part of each model in use; a modelled vehicle's box collapses to nothing and the boxes stay for the rest. The cost per frame grows with the vehicles near the player, not with the 2 048 of the cap.

**Determinism.** A drive with vehicle art and one without save the same recording byte for byte (`tests/vehicle_art.gd`, 180 steps with steering and braking): the art reads the frames and never writes the simulation.

**Tests.** `crates/godot-bridge/src/art/tests.rs` (vehicle reader: versions, kinds, inconsistent tables, cuts; hand-built fixtures) and `crates/godot-bridge/tests/art_real.rs` (real package, skips without it); `apps/godot-project/tests/vehicle_art.gd` (synthetic package from `art_fixture.gd`: reader frames, finding the package, loader, sharing, model choice, the car, the traffic transforms, the menu, loading screen, Esc, determinism, fallbacks; plus the real package when present); `apps/godot-project/tests/vehicle_shot.gd` (screenshots and frame times with a real renderer, `xvfb-run` is enough; the real GPU check is the owner's).

**Measured** (llvmpipe, debug build of the extension, warm cache): see `docs/TEST_REPORT.md` ("Godot: vehículos de CARLA").

**Known limits.** No level of detail (the heaviest body is 62 000 triangles), no collision, no damage or lights, wheels baked at the reference pose (no suspension travel), no wheel state from the core for traffic (derived), models are not scaled to the simulation's box, two-wheelers are not used by the simulation, the materials are the stage 1 slot model (paint colour tints of the master materials are not evaluated, so many bodies read dark), and the interior camera is placed by proportions, not by the seat of each model.

## Mesh source layout

Spike of H3-9 stage 2, clean-room: the layout below was derived from the bytes of five non-denied samples (a trash can, a bush, two houses and a construction-site building) and checked by recovering plausible geometry from all of them; no engine or third-party parser code was read or copied. The reader is `apps/carla-art/src/mesh.rs`, `carla-art probe-mesh <mesh.uasset> [--obj out.obj]` prints its numbers; the extraction (stage 2) writes the result as the blobs described above (`meshpack.rs`).

**Where the geometry is.** A `StaticMesh` export has no render data; its `SourceModels` property says "one source model per level of detail", and the models themselves are in the bulk data after the exports, as consecutive chunked zlib containers (the same container as a texture source: tag `0x9e2a83c1` and four zero bytes, chunk size, compressed total, uncompressed total, a table of `(compressed, uncompressed)` pairs, one zlib stream per chunk; all `i64`). The file ends with the tag once more (4 bytes). All five samples have one source model; a mesh without a source (a few hundred bytes of properties) is a typed error, not a panic.

**The inflated model** is the editor's mesh description, little-endian, in this order:

| Part | Layout |
|---|---|
| element containers | `i32 size`, then `ceil(size / 32)` `u32` allocation words (bit `i` of word `i / 32` says index `i` is in use). Records follow **only for the allocated indices**, in index order. A container may have free slots (the bush has 58 edges in a container of 80); references are by index, so indices are closed up on reading and a reference to a free slot is an error. |
| 1. vertices | container, no records |
| 2. vertex instances | container, `i32 vertex index` per instance. An instance is a corner with its own normal and UVs. |
| 3. edges | container, two `i32` vertex indices per edge (skipped) |
| 4. polygons | container; per allocated polygon an `i32` side count `n`, `n` `i32` vertex-instance indices (the perimeter contour; `n` is 0 when the editor kept only the triangulation, as in the first samples) and the `i32` polygon group (material slot) |
| 5. polygon groups | container, no records |
| 6. attribute sets | five, in the order vertices, instances, edges, polygons, groups: `i32 count`, `i32 attributes`, then per attribute below. `count` is either the number of **allocated** elements or one more than the **last allocated id** (free slots in between hold unused values, and the values are then indexed by element id); both are read |
| 7. triangles | container, 16 bytes per triangle: three `i32` vertex-instance indices and the `i32` polygon of the triangle; an (empty) attribute set follows and is not read. **Absent** in some meshes (the data ends after the group attribute set): then the triangles are derived from the polygon contours (a contour of 3 is one triangle; larger ones are ear-clipped) |

One attribute: `FString name`, `i32 type`, `i32 count`, `i32 indices`, then per index `i32 element size`, `i32 count` and `count * size` bytes; then the default value (element size bytes, four for a bool) and an `i32` flags word. A name attribute (`type 6`) has per index `i32 count` and that many `FString`s, and its default is an `FString`. Types: 0 four floats, 1 three floats, 2 two floats, 3 float, 4 int, 5 bool (one byte per element), 6 name. The attributes that are read:

| Set | Attribute (type) | Meaning |
|---|---|---|
| vertices | `Position` (1; the stored name has a trailing space) | position in centimetres |
| instances | `TextureCoordinate` (2, one block per UV set, 3 in a typical mesh) | UVs, origin at the top left |
| instances | `Normal` (1) | unit normal |
| groups | `ImportedMaterialSlotName` (6) | slot name of each polygon group |

`CornerSharpness`, `Tangent`, `BinormalSign`, `Color`, `IsHard` and `CreaseSharpness` are present and are validated and skipped. In every sample a triangle owns its three vertex instances (triangle `t` uses instances `3t`, `3t+1`, `3t+2`) and the polygon of a triangle is the triangle itself, so the geometry is a triangle soup with shared vertices but not shared corners; the reader does not rely on that.

**Material slots.** The group names are matched by name to the `StaticMaterials` property of the `StaticMesh` export (`ImportedMaterialSlotName`, `MaterialSlotName`, `MaterialInterface`); the material is an import of the mesh package, so a slot gives the package and object of its material, which are the ones already extracted in stage 1.

**Frame and units.** The editor stores centimetres, Z up, **left-handed** (X forward, Y right), with clockwise front faces. The project frame is metres, Z up, right-handed: `(x, y, z) -> (x / 100, -y / 100, z / 100)`, normals `(x, y, z) -> (x, -y, z)`, and the triangle order is **kept**: mirroring Y turns clockwise into counter-clockwise, so faces stay outward. This is what `mesh::to_metres` and `to_frame` do. The sign of the signed volume was used to confirm it (outward faces give a positive volume after the conversion, negative before).

**Checks and limits of the reader.** Every count is limited (4 194 304 elements per container, 256 MiB inflated, 16 source models, 64 attributes, 16 indices) before it allocates, every read is bounds-checked, every index is checked against its container, positions must be finite and truncated or corrupted data is a typed error (`MeshError`), never a panic; the unit and integration tests cut and flip hand-built fixtures at every byte. Not covered by the five samples (the full extraction counts them, see the report in `docs/CARLA_IMPORT.md`): meshes whose polygons are larger than a triangle (the triangle records carry the polygon), attribute types other than the seven above, and source models of a different version. What is not recovered on purpose: tangents, vertex colours and edge flags.

Recovered from the samples (see `docs/CARLA_IMPORT.md` for the run):

| Sample | Vertices | Triangles | Slots | Size in metres (X, Y, Z) |
|---|---|---|---|---|
| trash can | 118 | 192 | 1 | 0.64 x 0.57 x 0.85 |
| bush | 27 | 32 | 1 | 0.39 x 0.39 x 0.48 |
| house (`House03`) | 523 | 972 | 4 | 17.2 x 15.9 x 8.85 |
| terraced house | 480 | 849 | 7 | 9.87 x 8.95 x 7.39 |
| construction-site building | 520 | 780 | 1 | 48.0 x 36.1 x 88.1 |
