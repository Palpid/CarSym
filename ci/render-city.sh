#!/usr/bin/env bash
# Renders PNGs of a built city (ci/build-city.sh) with Godot under xvfb (software GL, no GPU),
# into target/tmp/city/<preset>/. A tiny standalone Godot project (apps/city-visuals/render) is
# copied to target/tmp first, so nothing is written into apps/godot-project or the source tree.
#
#   ci/render-city.sh cc0|local-carla [views]     views: comma list, default streetA,streetB,aerial,roads
#
# `roads` is the aerial view with the OpenDRIVE road edges (red) and reference lines (yellow) drawn on
# top, the picture that shows the alignment. Personal-use output of the local-carla preset stays in target/tmp.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
preset="${1:?usage: ci/render-city.sh <cc0|local-carla> [views]}"
views="${2:-streetA,streetB,aerial,roads}"
city="${CITY_DIR:-data/raw/city}"
[[ "$city" == /* ]] || city="$PWD/$city"
shots="target/tmp/city/${preset}"
work="target/tmp/city-render"
mkdir -p "$shots"; rm -rf "$work"; cp -r apps/city-visuals/render "$work"
python3 -I apps/city-visuals/xodr_lines.py "${city}/eixample.xodr" "target/tmp/city/lines.json"
eval "export $(python3 -I apps/city-visuals/views.py target/tmp/city/lines.json | tr '\n' ' ')"
export VIEW_roads="-170,-260,150,0,0,0,55"
export CITY_GLB="${city}/out/${preset}/city-${preset}.glb" SHOT_DIR="$PWD/${shots}" SHOT_PREFIX="${preset}-"
export ROAD_LINES="$PWD/target/tmp/city/lines.json"
# the road overlay is drawn in every view; render the plain views first without it
for view in ${views//,/ }; do
  if [[ "$view" == roads ]]; then
    SHOT_VIEWS=roads xvfb-run -a godot --path "$work" --rendering-driver opengl3 --resolution 1280x720 --script res://shot.gd 2>&1 | rg "saved|loaded|ERROR"
  else
    ROAD_LINES="" SHOT_VIEWS="$view" xvfb-run -a godot --path "$work" --rendering-driver opengl3 --resolution 1280x720 --script res://shot.gd 2>&1 | rg "saved|loaded|ERROR"
  fi
done
