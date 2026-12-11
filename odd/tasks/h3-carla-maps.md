# H3 — CARLA maps (authorised conversion)

Branch: feature/h3-carla-maps (from develop e1890a7). Delivery strategy: ask-on-risk.

## Objective
Convert a complete, authorised CARLA map (first target: Town05) into an installable `.carsymmap` with a reproducible pipeline, plus a data-only vehicle catalogue. Linux only.

## Authorised scope and licence status
- The owner holds a written authorization from the CARLA project team (CVC/UAB) covering .xodr, maps, geometry, assets, porting and redistribution; CARLA acknowledgement must be kept; third-party material stays under its own licence. The letter itself is NOT stored in the repo (owner decision). Docs state only that the authorization exists.
- Vehicle brand names and Unreal content count as third party: catalogue is data-only with generic names, CARLA blueprint id kept as provenance.
- Avoid Town10/Town15 as first target (possible real-place sources unknown).

## Tasks
- [ ] H3-1 Licence record: DATA_LICENSES.md + THIRD_PARTY_NOTICES.md entry for CARLA (MIT code, CC-BY assets, written authorization exists without quoting it, pinned release).
- [ ] H3-2 Acquisition + reproducible pipeline: script that obtains Town05 .xodr for a pinned CARLA version (export from a server or Content tarball), records SHA-256 and size, stores it outside git (data/raw).
- [ ] H3-3 Importer gaps in sim-map found by probing Town05 (poly3/paramPoly3, tolerances, lateralProfile, junction types), with trimmed fixtures and tests. Unsupported errors are the work list.
- [ ] H3-4 Converter + package: wrap the .xodr into `.carsymmap` (spawn points, barriers, attribution), respect the 4 MiB limit, `simctl map validate`, traffic run.
- [ ] H3-5 Vehicle catalogue: data-only manifest (dimensions, mass, class, blueprint id), generic names.
- [ ] H3-6 Install and verify: docs, install/remove, end-to-end simctl check, owner check in Godot.

## Known risks
Large Maps exceed the 4 MiB limit; signals/objects are ignored by the importer (synthetic signals remain); highways with banking are rejected.

## Evidence
(none yet)
