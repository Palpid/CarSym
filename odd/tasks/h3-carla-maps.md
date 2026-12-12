# H3 — CARLA maps (authorised conversion)

Branch: feature/h3-carla-maps (from develop e1890a7). Delivery strategy: ask-on-risk.

## Objective
Convert a complete, authorised CARLA map (first target: Town05) into an installable `.carsymmap` with a reproducible pipeline, plus a data-only vehicle catalogue. Linux only.

## Authorised scope and licence status
- The owner holds a written authorization from the CARLA project team (CVC/UAB) covering .xodr, maps, geometry, assets, porting and redistribution; CARLA acknowledgement must be kept; third-party material stays under its own licence. The letter itself is NOT stored in the repo (owner decision). Docs state only that the authorization exists.
- Vehicle brand names and Unreal content count as third party: catalogue is data-only with generic names, CARLA blueprint id kept as provenance.
- Avoid Town10/Town15 as first target (possible real-place sources unknown).

## Tasks
- [x] H3-1 Licence record: DATA_LICENSES.md + THIRD_PARTY_NOTICES.md entry for CARLA (MIT code, CC-BY assets, written authorization exists without quoting it, pinned release).
- [x] H3-2 Acquisition + reproducible pipeline: script that obtains Town05 .xodr for a pinned CARLA version (export from a server or Content tarball), records SHA-256 and size, stores it outside git (data/raw).
- [x] H3-3 Importer gaps in sim-map found by probing Town05 (poly3/paramPoly3, tolerances, lateralProfile, junction types), with trimmed fixtures and tests. Unsupported errors are the work list.
- [x] H3-4 Converter + package: wrap the .xodr into `.carsymmap` (spawn points, barriers, attribution), respect the 4 MiB limit, `simctl map validate`, traffic run.
- [x] H3-5 Vehicle catalogue: data-only manifest (dimensions, mass, class, blueprint id), generic names.
- [ ] H3-6 Install and verify: docs, install/remove, end-to-end simctl check, owner check in Godot.

- [x] H3-7 (done: commits 3a18d82, ece0c10, f9664aa; 43,337 files inventoried in docs/CARLA_CONTENT_INVENTORY.md; full ci/check.sh passed; design for H3-8/H3-9 in docs/CARLA_IMPORT.md) CARLA content inventory: list every file of the pinned content tarball (path, size, sha256, type) without redistributing anything; classify by category; feed the assets manifest as pending_verification; study which open tools read the Unreal formats (.uasset/.umap/.uexp) and their licences; report before building extractors.
- [x] H3-8 (done: see Evidence) Data extractor: signals and objects from the .xodr (Town05 really has 59 signals, 211 signalReferences, 53 controllers, 138 objects) into the map package as optional neutral `map.objects.json`, replacing synthetic signals where a controller governs the lane.
- [ ] H3-9 (stage 1 textures and materials done, see Evidence; stage 2 meshes and stage 3 vehicles open) Art extractor (owner accepted the residual risk after three written CARLA replies): meshes and textures of buildings, vegetation and street furniture first; vehicles last; brand names and logos stay out; everything lands as pending_verification in assets/assets-manifest.json and out of public distributions until reviewed.

## Known risks
Large Maps exceed the 4 MiB limit; signals/objects are ignored by the importer (synthetic signals remain); highways with banking are rejected.

## Evidence
- H3-1 1d373c6, H3-2 6f3524f (Town05 copy from CARLA-org scenario_runner commit 68842007, SHA-256 7edc53b0, not verified identical to 0.9.15; owner accepted).
- H3-3 92d8231 + b72e52a: map limit 16 MiB, package 32 MiB, no schema bump; inline MCP maps still bounded by the 8 MiB request line.
- H3-4 73b9e47: apps/carla2carsymmap, ci/make-town05.sh, assets/maps/town05/town05.carsymmap (2.4 MB, sha 94f9c634, byte-identical in two runs), 16 spawn points. Minify rounds to 10 significant digits (4 and 5 decimals break the map).
- Parent re-ran: carla2carsymmap traffic test passes with no SKIPPED: 100 cars 5.34 m/s, longest stop 41.9 s; 200 cars 4.48 m/s, 81.0 s; 0 despawns; largest component 93.4 %. Full ci/check.sh PASSED (builder). Real-map tests skip in a clean clone.
- Open: H3-5 catalogue, H3-6 install/Godot check by owner; no native review of H3 yet; signals/objects in the xodr are ignored (synthetic signals).
- Owner checked Town05 in Godot (2026-12-11): works, also fine with 2048 vehicles.
- H3-5 c483959, 6c3f8b8, d469214, e0c1d77, 8257527: data-only catalogue assets/vehicles/carla-vehicles.json (39 CARLA 0.9.15 blueprints, generic names, provenance = blueprint id), `list_vehicle_catalogue` (CLI + MCP), 32 four-wheeled drivable, 7 two-wheeled listed non-drivable. Sizes from CARLA 0.9.16 blueprint_sizes_vehicle.json (not verified identical to 0.9.15); wheelbase and mass are estimates on all rows (~30 % error); suspension/tyres/engine derived (`placeholder: true`). Parent re-ran catalogue (10) and vehicles (5) tests; builder full ci/check.sh PASSED. Godot menu still lists only 3 vehicles (menu.gd/smoke.gd outside builder surface).
- Godot menu (5e37e4a, e2dddca, 9e008e5): bridge exposes all 35 drivable vehicles; menu lists 3 hand-picked then 32 catalogue vehicles grouped by class (headers via add_separator); size/mass in tooltips; smoke.gd checks it (godot-smoke ran for real); builder full ci/check.sh PASSED; parent re-ran godot-bridge tests. Catalogue names/class headers are in English next to the Spanish UI (follow-up: Spanish display map). Owner check in Godot pending.
- Native review of H3-3 + H3-4 (base 6f3524f..73b9e47, high risk, 4 lenses): APPROVED, acknowledged, no correction. Advisory (non-blocking): WARNING limits raise to 16/32 MiB (sim-api limits.rs, sim-assets package.rs: memory cost of larger packages), WARNING Town05 traffic test passes silently with SKIPPED when data/raw is absent; SUGGESTIONs: main.rs arg closure, unused pack option spawn, duplicated spawn limit, ci/make-town05.sh deps check, minify edge cases, CLI partial write. Reviewed boundary is now 73b9e47.
- Assets manifest + gate (aa1615e, b31a995): assets/assets-manifest.json (9 records), ci/check-assets-manifest.sh/.py wired into ci/check.sh and ci/package-linux.sh; 23 tests + 16 mutations killed (builder); builder full ci/check.sh PASSED; parent re-ran --self-test. Not run: package-linux.sh (needs Godot templates). carla-vehicles ships as attribution_required / open (blueprint ids keep maker names as provenance).
- Owner decision (2026-12-12): after a third written reply from CARLA (art included, no asset inventory, third-party stays restricted) accept the residual risk and build a CARLA extractor; extracted items stay pending_verification in the manifest and out of public distributions until reviewed. Content tarball 20231108_c5101a5 (21.5 GB) downloading to data/raw/carla-content (gitignored).
- H3-8 62fd71f (sim-map parser), e2a319b (package entry), 7e3557b (converter, drops userData/names), 5b6902b (traffic), b687522 (first town05 1.1.0 rebuild), 212dc98 (sim-api summary counts), ff050ca (docs), 352251e (final rebuild: town05 1.1.0, sha 436227c5, 2 010 112 bytes). Town05: 59 signals (54 lights), 211 refs, 53 controllers, 138 objects, byte-identical rebuilds. Traffic x100: 41.9 s/5.34 -> 73.3 s/4.18 m/s; x200: 81.0 s/4.48 -> 73.7 s/3.92 (111 of 150 heads from the map, up to 4 phases). Deviation: old readers REJECT packages with the extra entry (exact 3-entry container); no schema bump. Not done: docs/TRAFFIC_MODEL.md and godot-bridge label still say synthetic (outside surface).
