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
