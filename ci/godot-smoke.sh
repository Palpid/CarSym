#!/usr/bin/env bash
# Headless checks that need Godot: the smoke test of the scene and the Godot side
# of the interface equivalence tests (G03 and G08, record and replay).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

godot=${GODOT:-godot}
project=apps/godot-project
log=$(mktemp)
scratch=$(mktemp -d)
trap 'rm -rf "$log" "$scratch"' EXIT

ci/build-godot-bridge.sh debug linux

# Godot exits 0 after script errors, so the log is checked as well.
run() {
  local status=0
  timeout 300 "$godot" --headless --path "$project" "$@" >"$log" 2>&1 || status=$?
  printf '%s\n' "$(<"$log")"
  # The smoke test provokes one failure on purpose.
  if ((status != 0)) || rg 'SCRIPT ERROR|^ERROR:' "$log" | rg -qv '^ERROR: SMOKE-EXPECTED'; then
    echo "godot $* failed (exit $status)" >&2
    exit 1
  fi
}

# The tests install maps, but never into the user's own directory.
export CARSYM_DATA_DIR=$scratch/data
export SMOKE_PACKAGE=$scratch/hill.carsymmap
cargo run --quiet --locked -p simctl -- map pack tests/fixtures/packages/hill "$SMOKE_PACKAGE"
# The 4x4 block grid, for traffic on a bigger map than the circuit.
export SMOKE_GRID=$scratch/synthetic-grid.carsymmap
ci/make-synthetic-grid.sh "$SMOKE_GRID" >/dev/null

# A fresh checkout has no .godot/, which is where extensions are registered.
run --import
run --script res://tests/smoke.gd
rg -qx 'SMOKE OK' "$log" || { echo "the smoke test did not finish" >&2; exit 1; }

# The optional art loader (docs/ART_PACKAGE.md, "Godot loader"): against a tiny
# synthetic package built by the test itself, then against the real local
# package of Town05, which prints SKIPPED when it is not there (it never is in a
# clean checkout). No art package may be found by accident in either run.
mkdir -p "$scratch/art"
export SMOKE_ART_DIR=$scratch/art
export CARSYM_ART_PACKAGE=$scratch/art/absent.carsymart
# Nor a vehicle package (docs/ART_PACKAGE.md, "Godot loader for vehicles"): none found by accident.
export CARSYM_VEHICLE_ART_PACKAGE=$scratch/art/absent-vehicles.carsymart
run --script res://tests/art_smoke.gd
rg -qx 'ART SMOKE OK' "$log" || { echo "the art smoke test did not finish" >&2; exit 1; }
# The credits screen, and leaving the art while it loads (the loading screen, the
# "locked object" regression, the cancel, the fallback, determinism).
run --script res://tests/credits.gd
rg -qx 'CREDITS OK' "$log" || { echo "the credits test did not finish" >&2; exit 1; }
unset CARSYM_ART_PACKAGE
export SMOKE_TOWN05=$PWD/assets/maps/town05/town05.carsymmap
run --script res://tests/art_loading.gd
rg -q '^ART LOADING OK' "$log" || { echo "the art loading test did not finish" >&2; exit 1; }
run --script res://tests/art_real.gd
rg -q '^(ART REAL OK|SKIPPED art_real)' "$log" || { echo "the real art test did not finish" >&2; exit 1; }

# The optional vehicle art (H3-13, a local-only package): against a tiny synthetic vehicle package
# built by the test itself (reader, loader, the player's car, the traffic, the menu option, the
# loading screen, a drive byte-identical to one without art, the fallbacks), then against the real
# local package, which prints SKIPPED when data/raw has none. The real one is looked up by the test
# itself (it clears the variable above for that part only).
run --script res://tests/vehicle_art.gd
rg -qx 'VEHICLE ART OK' "$log" || { echo "the vehicle art test did not finish" >&2; exit 1; }

# The optional OSM city (docs/CITY_VISUALS.md, "Godot node"): against tiny synthetic glb files and map
# packages built by the test itself (frame alignment and its refusal, safe freeing while loading, the
# menu option, the loading screen, a drive byte-identical to one without the city), then against a real
# built city, which prints SKIPPED when data/raw has none (it never does in a clean checkout). No city
# may be found by accident: the data directory is the scratch one and CARSYM_CITY_GLB is unset.
unset CARSYM_CITY_GLB
run --script res://tests/city_smoke.gd
rg -qx 'CITY SMOKE OK' "$log" || { echo "the city smoke test did not finish" >&2; exit 1; }
export SMOKE_EIXAMPLE=$PWD/assets/maps/eixample/eixample.carsymmap
run --script res://tests/city_real.gd
rg -q '^(CITY REAL OK|SKIPPED city_real)' "$log" || { echo "the real city test did not finish" >&2; exit 1; }

GODOT=$godot cargo test --locked -p integration-tests --test equivalence --test replay -- --ignored
