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
#       --pack town05.carsymmap --id town05 --version 1.0.0 --spawns 16 [--out min.xodr] [--digits N|none]
```

`carla2carsymmap` (`apps/carla2carsymmap`) is an offline tool like `osm2xodr`: it reads one file, never uses the network, and no game or core crate depends on it. Packaging is `osm2xodr::pack::pack_with_spawns`, the same writer as the OSM maps; the tool adds the minifier, the spawn points and the CARLA `LICENSES` text. The same input and options always give the same bytes (checked: two runs, one SHA-256).

**Limits (H3-3).** The `max_map_bytes` limit rose from 4 MiB to 16 MiB and the package limit from 8 to 32 MiB, in `sim-assets` and in the `sim-api` defaults (so CLI, MCP and the game agree); the reasoning, including why `schema_version` does not change, is in `docs/MAP_FORMAT.md`. The importer needed no change for Town05: the probe above found no `Unsupported` error, and no fixture was added for importer gaps because there are none.

**Minifier.** It rewrites the XML without whitespace between elements, comments or processing instructions, and rounds numeric attributes (not ids, names or references) to **10 significant digits**, printed in the shortest plain form. Size: 4 651 162 bytes become 3 748 106 with whitespace alone and 2 389 565 with rounding; the package is 2 396 672 bytes (2.4 MB, under the ~3 MB the repository is willing to commit without a separate justification).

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

