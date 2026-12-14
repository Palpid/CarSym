# Vehicle catalogue (H3-5)

A data-only list of road vehicles, with generic names, taken from the CARLA vehicle blueprint library: size, wheelbase, mass, class and the id of the CARLA blueprint each row was read from. It holds no mesh, texture or logo, and no maker or model name in any user-facing field. Licence status: `docs/DATA_LICENSES.md`, section 6 (a written authorization from the CARLA project team exists for CARLA-owned assets; brand names and trademarks are third party and are not redistributed).

File: `assets/vehicles/carla-vehicles.json` (14.8 kB, id `carla-vehicles`, version `1.0.0`). It is compiled into the application (`include_str!` in `sim-assets`, like the included map), validated when it is read, and rebuilt by `ci/make-vehicle-catalogue.sh`.

## Interfaces

| Interface | How |
|---|---|
| `list_vehicle_catalogue` (MCP tool, `simctl vehicle catalogue`, `session`) | All 39 rows with `drivable`, the source, the licence and how each estimate was made |
| `list_vehicles` (`simctl vehicle list`) | `sedan`, `compact` and `van` (hand-picked, as before) followed by the 32 four-wheeled rows, each with a full `spec` and the row in `catalogue` |
| Godot menu (`SimBridge.catalog`) | The same 35 drivable vehicles of `list_vehicles`, in the same order: the three hand-picked ones under "Vehículos básicos", then the catalogue rows under one header per class (car, pickup, SUV, truck, van). Only the generic name is shown (id and blueprint id never are); size and mass are in the tooltip of each entry. The default vehicle (`sedan`) is unchanged. The two-wheeled rows do not appear |
| `create_world` / scenario `vehicle` | Any id of `list_vehicles`; every vehicle of a world is of that kind |

A catalogue row becomes a `sim_physics::VehicleSpec` with `VehicleSpec::from_body`. The length, width, height, wheelbase and mass of the row are kept exactly (the chassis box is the bounding box of the body: `chassis_half_extents` is half of the three sizes). The rest is derived from the class and is as provisional as the three hand-picked vehicles: track 0.8 of the width (the bounding box includes mirrors); wheel radius, spring and damper rates, engine, reverse and brake force per kilogram and top speed from a table per class; tyre grip and forces lowered where the body is so tall or short that the full values would roll or pitch it (`VehicleSpec::validate` accepts every row). The 7 rows with two wheels (3 bicycles, 4 motorbikes) are listed but `create_world` refuses them: the physics model has four wheels.

Traffic is not changed: `sim-traffic` keeps its own agent sizes, and its pinned equivalence digests did not move. Choosing a catalogue vehicle for traffic classes is not done.

## Format (`schema_version` 1)

```json
{
  "schema_version": 1, "id": "carla-vehicles", "version": "1.0.0",
  "source": "...", "license": "MIT AND CC-BY-4.0",
  "attribution": "CARLA Simulator, CVC/UAB, https://carla.org",
  "estimate_methods": { "wheelbase": "...", "mass": "..." },
  "vehicles": [{
    "id": "electric-sedan", "name": "electric sedan", "class": "car", "wheels": 4,
    "length_m": 4.79, "width_m": 2.16, "height_m": 1.49,
    "wheelbase_m": 2.87, "mass_kg": 1850,
    "provenance": "vehicle.<maker>.<model>", "estimated": ["wheelbase", "mass"]
  }]
}
```

Validation (`sim_assets::VehicleCatalogue::parse`, errors `AssetError::Catalogue`, code `invalid_package`): at most 256 KiB and 256 vehicles; `schema_version` must be 1 (another is `unsupported_package`); unknown or repeated fields are refused; the header texts are non-empty and at most 500 bytes; ids are 1 to 64 of `a-z`, `0-9`, `-` and **strictly increasing** (so the order is deterministic and ids are unique); names (printable ASCII, at most 64 bytes) and provenances are unique; `class` is one of `bicycle`, `motorbike`, `car`, `suv`, `pickup`, `van`, `truck`, and `wheels` must be the 2 or 4 of that class; length 0.5 to 30 m, width 0.3 to 5 m, height 0.4 to 8 m, wheelbase 0.2 m up to less than the length, mass 1 to 100 000 kg, all finite; every field named in `estimated` has an entry in `estimate_methods`. No code reads the catalogue through a hash map: rows are a sorted array and estimate methods a `BTreeMap`.

## Sources and retrieval

Retrieved on **2026-12-11**.

| What | Source | Fixed by |
|---|---|---|
| Length, width, height | `PythonAPI/examples/nvidia/nurec/blueprint_sizes_vehicle.json` of `carla-simulator/carla`, tag 0.9.16 (MIT). It stores, per blueprint, the half extents of the bounding box that the CARLA server reports; the catalogue doubles them and rounds to 1 cm | commit `294096eb1c38eabf246e4f3a9cdab704e33a7f4c`, file SHA-256 `af43f76c8bc2963cf1f0caaec3225f04922120b8b893abfc582624686e2f83e5` (checked by the script) |
| Blueprint ids and which blueprints exist | `Docs/bp_library.md` of CARLA 0.9.15 (the release pinned in `docs/DATA_LICENSES.md`) | tag 0.9.15 |
| The one mass found | Validation file of the vehicle-authoring example of CARLA branch `ue58-dev` (a mid-size electric sedan: 1850 kg, bounding-box extents 2.347 x 1.044 x 0.7215 m) | commit `a8523c65b7ee4a1d4f5d3f3cc337ec60eae1d62d` |

Caveats, all real:

- The size table is from the 0.9.16 tag; the blueprint list is from 0.9.15. The 0.9.16 table has two more blueprints (a heavy truck and a coach), which are left out: the catalogue has the **39** blueprints of 0.9.15. Whether each 0.9.15 asset has the same bounding box as in 0.9.16 was not verified (the 0.9.15 content is a 21 GB archive, see `docs/CARLA_IMPORT.md`).
- Sizes are bounding boxes of the whole body, mirrors included, so widths are 5 to 15 percent larger than the width of the body.
- **Wheelbase and mass are not CARLA data for any row** (CARLA publishes neither in the repository or the documentation; they live inside the Unreal blueprints). Every row lists both in `estimated`:
  - Wheelbase = length times a ratio per class (bicycle 0.65, motorbike 0.68, car 0.60, SUV 0.58, pickup 0.60, van 0.60, truck 0.62), rounded to 1 cm. The ratios are typical of road vehicles; they were not measured on CARLA.
  - Mass = bounding-box volume times 120 kg/m3, rounded to 5 kg, for vehicles with four wheels; 15 kg for a bicycle and 200 kg for a motorbike (nominal values for the class). 120 kg/m3 reproduces the single CARLA mass above from its bounding box. It is one mean applied to very different bodies: expect errors of about 30 percent (a van comes out heavy, a small hatchback light).
- The generic name and the class of each row are editorial: they describe the body style and size, chosen by looking at the blueprint; they are not CARLA data.
- `wheels` follows the class: 2 for `bicycle` and `motorbike`, 4 for the rest.

## Brand names

`provenance` is the only field that names a blueprint (for example `vehicle.<maker>.<model>`): it is a CARLA identifier, kept so a row can be traced to its source, and it is data, not a label. Ids, names, classes, licence texts and this document's examples use generic wording. `crates/sim-assets/tests/catalogue.rs` fails if a maker or model word appears in any user-facing string of the catalogue. The Godot menu shows the generic `name` of a catalogue row (never `provenance`); a hand-picked vehicle has a Spanish label of its own.

## Rebuilding

```sh
ci/make-vehicle-catalogue.sh      # downloads the pinned file, checks its SHA-256, rewrites assets/vehicles/carla-vehicles.json
```

The same input always gives the same bytes. The script holds the editorial table (blueprint to name and class) and the estimate rules above.

## Vehicle art (H3-10, local use only)

`carla-art extract-vehicles` extracts the 39 catalogue vehicles complete (body, separate wheels, glass, lights, materials, textures, manufacturer emblems included) into a local-only `vehicles*.carsymart` package under `data/raw/`. The catalogue stays the key (ids, wheel count, size) and the reference for the checks: the bounding box of every extracted vehicle is compared with `length_m`, `width_m`, `height_m`, and the wheelbase and track of the baked wheels with `wheelbase_m`. The catalogue itself still carries no mesh, texture or emblem. Details, containment and deviations: `docs/ART_PACKAGE.md` ("Vehicle package") and `docs/CARLA_IMPORT.md`.
