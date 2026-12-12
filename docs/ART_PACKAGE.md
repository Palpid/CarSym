# Art package (`.carsymart`)

An optional package, separate from the map package (`.carsymmap`), that carries the art of one map: stage 1 holds the **textures and materials**; meshes (stage 2) are not built yet. The simulation, the server, the CLI and the MCP server never need it; only a presentation layer reads it, and a map works without it. It is made offline by `apps/carla-art` from the CARLA content tarball and is never committed: every package is `pending_verification` and `ships_in_distribution: false` until a person has reviewed it (`assets/assets-manifest.json`, record `carla-art-package-format`).

## Container

An uncompressed POSIX ustar archive, the same family as `.carsymmap` (`crates/sim-assets/src/archive.rs`). That reader accepts only the five fixed names of a map package, so the art package has its own reader and writer in `apps/carla-art/src/container.rs`. Rules:

- Regular files only, mode `0644`, owner and time zero, no pax or GNU headers, no directory entries.
- Names are `[A-Za-z0-9._-]`, not starting with a dot, with at most one `textures/` prefix; less than 100 bytes. A name is never used as a file-system path by the reader.
- Entries are sorted by name and `MANIFEST.json` is **last**, so the manifest can list the hash of everything before it. Two runs over the same tarball give the same bytes.
- No compression, so nothing expands. The reader refuses unknown names, duplicates, bad checksums, trailing data, and entries or totals above its limits (128 MiB per entry, 2 GiB in total, 20 000 entries).

## Contents

| Entry | Meaning |
|---|---|
| `LICENSES` | Attribution ("CARLA Simulator, CVC/UAB, <https://carla.org>"), the declared licence (CC-BY-4.0), the statement that third-party content is not verified, and the licence file of the source tarball verbatim when it has one. No text of any authorization letter. |
| `materials.json` | `schema_version`, `materials[]` and `textures[]` (below). |
| `textures/tNNNN.png` | The source PNG of each texture, byte for byte as stored in the content package (not re-encoded, not resized). Identical images are stored once. |
| `MANIFEST.json` | `schema_version`, `format: "carsymart"`, `stage`, `map`, `source` (tarball name, SHA-256 and size), `licence`, `redistribution: "pending_verification"`, `ships_in_distribution: false`, `counts`, and `files[]` with `path`, `bytes` and `sha256` for every other entry. |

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

1. every `.umap` whose path names the map (the sublevels of `Town05_Opt`) contributes the static meshes it places (their import tables; the geometry is not read);
2. every package whose path names the map is also a seed;
3. each seed mesh contributes the materials it uses; a seed material or texture is taken as it is;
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
```

`extract` reads the tarball **once** through the system `gzip -dc` (Linux only, as `carla-inventory`; no network, no new dependency) and hashes the compressed stream as it goes. The closure of the map is only known when the stream has ended, so every non-denied texture's source PNG is spilled to a cache directory during the pass (bounded: 24 GiB, then a typed error) and the cache is emptied at the end. `--max-texture-mib` (default 4096) caps the PNG bytes of the package: more is a typed error, never a silent cut. `probe <file.uasset>` prints what the reader finds in one package.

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
- Stage 2 (meshes): the geometry of an uncooked static mesh can be read (spike, see "Mesh source layout" below); it is not yet part of the package format and no mesh is extracted.

## Mesh source layout

Spike of H3-9 stage 2, clean-room: the layout below was derived from the bytes of five non-denied samples (a trash can, a bush, two houses and a construction-site building) and checked by recovering plausible geometry from all of them; no engine or third-party parser code was read or copied. The reader is `apps/carla-art/src/mesh.rs`, `carla-art probe-mesh <mesh.uasset> [--obj out.obj]` prints its numbers. No mesh is written to the package yet.

**Where the geometry is.** A `StaticMesh` export has no render data; its `SourceModels` property says "one source model per level of detail", and the models themselves are in the bulk data after the exports, as consecutive chunked zlib containers (the same container as a texture source: tag `0x9e2a83c1` and four zero bytes, chunk size, compressed total, uncompressed total, a table of `(compressed, uncompressed)` pairs, one zlib stream per chunk; all `i64`). The file ends with the tag once more (4 bytes). All five samples have one source model; a mesh without a source (a few hundred bytes of properties) is a typed error, not a panic.

**The inflated model** is the editor's mesh description, little-endian, in this order:

| Part | Layout |
|---|---|
| element containers | `i32 size`, then `ceil(size / 32)` `u32` allocation words (bit `i` of word `i / 32` says index `i` is in use). Records follow **only for the allocated indices**, in index order. A container may have free slots (the bush has 58 edges in a container of 80); references are by index, so indices are closed up on reading and a reference to a free slot is an error. |
| 1. vertices | container, no records |
| 2. vertex instances | container, `i32 vertex index` per instance. An instance is a corner with its own normal and UVs. |
| 3. edges | container, two `i32` vertex indices per edge (skipped) |
| 4. polygons | container, 8 bytes per polygon: an `i32` that was 0 in every sample, then the `i32` polygon group (material slot) |
| 5. polygon groups | container, no records |
| 6. attribute sets | five, in the order vertices, instances, edges, polygons, groups: `i32 count` (the number of **allocated** elements, not the size of the index space), `i32 attributes`, then per attribute below |
| 7. triangles | container, 16 bytes per triangle: three `i32` vertex-instance indices and the `i32` polygon of the triangle; an (empty) attribute set follows and is not read |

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

**Checks and limits of the reader.** Every count is limited (4 194 304 elements per container, 256 MiB inflated, 16 source models, 64 attributes, 16 indices) before it allocates, every read is bounds-checked, every index is checked against its container, positions must be finite and truncated or corrupted data is a typed error (`MeshError`), never a panic; the unit and integration tests cut and flip hand-built fixtures at every byte. Not covered: meshes whose polygons are larger than a triangle (the triangle records carry the polygon, so they should read, but no sample has one), attribute types other than the seven above, and source models of a different version. What is not recovered on purpose: tangents, vertex colours and edge flags.

Recovered from the samples (see `docs/CARLA_IMPORT.md` for the run):

| Sample | Vertices | Triangles | Slots | Size in metres (X, Y, Z) |
|---|---|---|---|---|
| trash can | 118 | 192 | 1 | 0.64 x 0.57 x 0.85 |
| bush | 27 | 32 | 1 | 0.39 x 0.39 x 0.48 |
| house (`House03`) | 523 | 972 | 4 | 17.2 x 15.9 x 8.85 |
| terraced house | 480 | 849 | 7 | 9.87 x 8.95 x 7.39 |
| construction-site building | 520 | 780 | 1 | 48.0 x 36.1 x 88.1 |
