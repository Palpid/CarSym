#!/usr/bin/env bash
# Builds the 3D city of the Eixample zone with OSM2World for one style preset and checks
# its alignment with the OpenDRIVE roads. Presentation data only; nothing here is read by
# the simulation. Everything is written below $CITY_DIR (default data/raw/city/, git-ignored; on a
# loaded disk a tmpfs directory outside the repository, such as /dev/shm/city, is much faster).
# docs/CITY_VISUALS.md.
#
#   ci/build-city.sh cc0           CC0 ambientCG textures (the distributable default)
#   ci/build-city.sh local-carla   tileable CARLA textures from the local art package
#                                   (personal local use only; never commit or distribute the output)
#
# The Godot app (apps/godot-project/city_visuals.gd) finds `city-<preset>.game.glb` under
# data/raw/city/out/<preset>/ (or `$CARSYM_DATA_DIR/city/<map>-<preset>.glb`, CARSYM_CITY_GLB,
# `-- --city=PATH`) and offers it in the menu as "Edificios de OSM (experimental)".
#
# Needs: a JVM, python3 with numpy, lxml and Pillow, osmium (only to cut the extract), the
# OSM2World zip (ci/fetch-osm2world.sh), data/raw/cataluna-latest.osm.pbf (docs/OSM_IMPORT.md)
# or an existing data/raw/city/eixample-city.osm, and for cc0 the texture zips
# (ci/fetch-city-textures.sh). Environment: OSM2WORLD_DIR (unzipped install), JAVA_XMX (8G),
# CITY_LOD (OSM2World level of detail, default 2: windows as textures, no 3D window frames).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

preset="${1:?usage: ci/build-city.sh <cc0|local-carla>}"
case "$preset" in cc0|local-carla) ;; *) echo "unknown preset $preset" >&2; exit 2 ;; esac

tools=apps/city-visuals
city="${CITY_DIR:-data/raw/city}"
[[ "$city" == /* ]] || city="$PWD/$city"
bbox="41.3895,2.1625,41.3945,2.1695"          # S,W,N,E of assets/maps/eixample
wide="2.1620,41.3890,2.1700,41.3950"           # W,S,E,N for osmium, a little wider than the map
lod="${CITY_LOD:-2}"
o2w="${OSM2WORLD_DIR:-data/raw/tools/osm2world-0.5.0-SNAPSHOT}"
out="${city}/out/${preset}"
styles="${city}/styles/${preset}"
mkdir -p "$out" "$styles"

[[ -f "${o2w}/OSM2World.jar" ]] || bash ci/fetch-osm2world.sh >/dev/null
[[ "$o2w" == /* ]] || o2w="$PWD/$o2w"

# 1. the OSM extract (ODbL data, never committed): buildings, trees, furniture, roads
if [[ ! -f "${city}/eixample-city.osm" ]]; then
  osmium extract -b "$wide" --strategy smart --overwrite data/raw/cataluna-latest.osm.pbf -o "${city}/eixample-city.osm.pbf"
  osmium cat --overwrite "${city}/eixample-city.osm.pbf" -o "${city}/eixample-city.osm"
fi

# 2. the OpenDRIVE of the same zone, with the frame origin the .carsymmap uses
if [[ ! -f "${city}/eixample.xodr" ]]; then
  cargo run --quiet --release --locked -p osm2xodr -- data/raw/eixample.osm --out "${city}/eixample.xodr" --bbox "$bbox" >/dev/null
fi
origin="$(python3 -I -c "
import re,sys
t=open('${city}/eixample.xodr').read(4000)
m=re.search(r'lat_0=([-0-9.]+) \+lon_0=([-0-9.]+)',t); print(m.group(1)+','+m.group(2))")"

# 3. textures: ambientCG (CC0) or the local CARLA sets, plus our own window drawing
if [[ "$preset" == cc0 ]]; then
  CITY_DIR="$city" bash ci/fetch-city-textures.sh >/dev/null
  python3 -I "$tools/textures.py" cc0 --zips "${city}/cc0" --out "${styles}/textures" >/dev/null
else
  package="${CARLA_ART_PACKAGE:-data/raw/carla-content/art/town05.carsymart}"
  python3 -I "$tools/textures.py" carla --package "$package" --out "${styles}/textures" >/dev/null
fi
python3 -I "$tools/make_windows.py" --out "${styles}/textures"
python3 -I "$tools/make_style.py" "$preset" --textures "${styles}/textures" --out "${styles}/style.properties"

# 4. tags per building (deterministic), OSM2World, then the project frame
python3 -I "$tools/osm_prep.py" "${city}/eixample-city.osm" "${out}/city-prepared.osm" --preset "$preset"
(cd "$o2w" && java -Xmx"${JAVA_XMX:-8G}" --add-exports java.base/java.lang=ALL-UNNAMED \
  --add-exports java.desktop/sun.awt=ALL-UNNAMED --add-exports java.desktop/sun.java2d=ALL-UNNAMED \
  -jar OSM2World.jar convert -i "${out}/city-prepared.osm" \
  --config "$o2w/standard.properties" --config "${styles}/style.properties" --lod "$lod" \
  -o "${out}/city-osm2world.glb" --logDir "${out}" 2>&1 | rg -v "^WARNING: (Final|Use|Mutating)" || true)
python3 -I "$tools/city_frame.py" "${out}/city-osm2world.glb" "${out}/city-${preset}.glb" \
  --project-origin "$origin" --bbox "$bbox" --margin 25

# 5. alignment against the OpenDRIVE roads
python3 -I "$tools/align_check.py" "${out}/city-${preset}.glb" --osm "${city}/eixample-city.osm" \
  --xodr "${city}/eixample.xodr" --project-origin "$origin" --bbox "$bbox" --json "${out}/alignment.json" >/dev/null
# 6. the game-ready glb: OSM2World roads dropped, tints in the vertex colours, merged per 128 m cell and kind
#    (apps/godot-project/city_visuals.gd loads city-<preset>.game.glb in preference to the full one)
python3 -I "$tools/city_pack.py" "${out}/city-${preset}.glb" "${out}/city-${preset}.game.glb" --preset "$preset"
sha256sum "${out}/city-${preset}.glb" "${out}/city-${preset}.game.glb" | tee "${out}/city-${preset}.glb.sha256"
echo "ok: ${out}/city-${preset}.glb and city-${preset}.game.glb (frame origin ${origin}); alignment report ${out}/alignment.json"
