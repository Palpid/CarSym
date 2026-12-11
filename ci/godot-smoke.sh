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

GODOT=$godot cargo test --locked -p integration-tests --test equivalence --test replay -- --ignored
