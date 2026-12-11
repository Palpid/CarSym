#!/usr/bin/env bash
# Rebuilds assets/maps/town05/town05.carsymmap from the official CARLA Town05
# OpenDRIVE file (fetched outside git by ci/fetch-carla-map.sh). Reproducible:
# the same input gives the same bytes. See docs/CARLA_IMPORT.md.
#
#   ci/make-town05.sh [out.carsymmap]     (default: assets/maps/town05/town05.carsymmap)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

out=${1:-assets/maps/town05/town05.carsymmap}
case $out in /*) ;; *) out=$PWD/$out ;; esac

bash ci/fetch-carla-map.sh
cargo run --quiet --release --locked -p carla2carsymmap -- data/raw/carla/Town05.xodr \
  --pack "$out" --id town05 --version 1.0.0 --spawns 16
report=$(cargo run --quiet --release --locked -p simctl -- map validate "$out")
for expected in '"valid":true' '"id":"town05"'; do
  if ! rg -qF -- "$expected" <<<"$report"; then
    echo "the generated package lacks $expected" >&2
    exit 1
  fi
done
echo "$out"
