#!/usr/bin/env bash
# Rebuilds assets/vehicles/carla-vehicles.json from the CARLA bounding-box table
# (pinned commit, SHA-256 checked) and the editorial table below (generic name and
# class of each blueprint). Reproducible: the same input gives the same bytes.
# Needs curl and jq. See docs/VEHICLE_CATALOGUE.md for sources and estimates.
#
#   ci/make-vehicle-catalogue.sh [out.json]   (default: assets/vehicles/carla-vehicles.json)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

out=${1:-assets/vehicles/carla-vehicles.json}

SRC_COMMIT="294096eb1c38eabf246e4f3a9cdab704e33a7f4c" # tag 0.9.16 of carla-simulator/carla
SRC_PATH="PythonAPI/examples/nvidia/nurec/blueprint_sizes_vehicle.json"
URL="https://raw.githubusercontent.com/carla-simulator/carla/${SRC_COMMIT}/${SRC_PATH}"
EXPECTED_SHA256="af43f76c8bc2963cf1f0caaec3225f04922120b8b893abfc582624686e2f83e5"

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --proto '=https' --max-filesize 1000000 -o "$tmp" "$URL"
actual="$(sha256sum "$tmp" | awk '{print $1}')"
if [[ "$actual" != "$EXPECTED_SHA256" ]]; then
  echo "error: ${SRC_PATH} has sha256 ${actual}, expected ${EXPECTED_SHA256}" >&2
  exit 1
fi

# blueprint id (without the "vehicle." prefix) | generic name | class
# Names and classes are editorial: they describe the body style and size, never a
# maker. Only the ids of CARLA 0.9.15 are kept; the table also has two later ones.
table='
audi.a2|subcompact hatchback|car
audi.etron|crossover suv|suv
audi.tt|sports coupe|car
bh.crossbike|cross bicycle|bicycle
bmw.grandtourer|station wagon|car
carlamotors.carlacola|light cab-over truck|truck
carlamotors.firetruck|fire truck|truck
chevrolet.impala|full-size sedan|car
citroen.c3|supermini hatchback|car
diamondback.century|road bicycle|bicycle
dodge.charger_2020|sport sedan|car
dodge.charger_police|police sedan|car
dodge.charger_police_2020|police sedan (newer generation)|car
ford.ambulance|ambulance|van
ford.crown|large sedan|car
ford.mustang|muscle coupe|car
gazelle.omafiets|city bicycle|bicycle
harley-davidson.low_rider|cruiser motorbike|motorbike
jeep.wrangler_rubicon|off-road suv|suv
kawasaki.ninja|sport motorbike|motorbike
lincoln.mkz_2017|executive sedan|car
lincoln.mkz_2020|executive sedan (newer generation)|car
mercedes.coupe|luxury coupe|car
mercedes.coupe_2020|luxury coupe (newer generation)|car
mercedes.sprinter|large van|van
micro.microlino|microcar|car
mini.cooper_s|small hatchback|car
mini.cooper_s_2021|small hatchback (newer generation)|car
nissan.micra|city hatchback|car
nissan.patrol|mid-size suv|suv
nissan.patrol_2021|full-size suv|suv
seat.leon|compact hatchback|car
tesla.cybertruck|electric pickup|pickup
tesla.model3|electric sedan|car
toyota.prius|hybrid liftback|car
vespa.zx125|scooter|motorbike
volkswagen.t2|classic van|van
volkswagen.t2_2021|classic van (newer generation)|van
yamaha.yzf|supersport motorbike|motorbike
'

mapping="$(jq -Rn '[inputs | select(length > 0) | split("|") | {bp: ("vehicle." + .[0]), name: .[1], class: .[2]}]' <<<"$table")"

mkdir -p "$(dirname "$out")"
jq --argjson map "$mapping" --arg commit "$SRC_COMMIT" --arg path "$SRC_PATH" '
  def cm: (. * 100 | round) / 100;
  def slug: ascii_downcase | gsub("[^a-z0-9]+"; "-") | sub("^-"; "") | sub("-$"; "");
  # The ratio of wheelbase to length, per class (see the estimate methods).
  def ratio: {bicycle: 0.65, motorbike: 0.68, car: 0.60, suv: 0.58, pickup: 0.60, van: 0.60, truck: 0.62}[.];
  (reduce .[] as $e ({}; .[$e[0]] = $e[1])) as $sizes
  | {
      schema_version: 1,
      id: "carla-vehicles",
      version: "1.0.0",
      source: ("CARLA 0.9.16, " + $path + " at commit " + $commit + ": bounding-box half extents of each blueprint"),
      license: "MIT AND CC-BY-4.0",
      attribution: "CARLA Simulator, CVC/UAB, https://carla.org",
      estimate_methods: {
        wheelbase: "length times a ratio per class: bicycle 0.65, motorbike 0.68, car 0.60, suv 0.58, pickup 0.60, van 0.60, truck 0.62; rounded to 1 cm. The ratios are typical of road vehicles, not read from CARLA.",
        mass: "bounding-box volume times 120 kg/m3 for vehicles with four wheels, rounded to 5 kg; 15 kg for a bicycle and 200 kg for a motorbike. 120 kg/m3 reproduces the only CARLA mass found (1850 kg for a mid-size electric sedan, in the validation file of the vehicle-authoring example of CARLA branch ue58-dev, commit a8523c65) from its bounding box; it is a mean over very different bodies, so expect errors of 30 percent."
      },
      vehicles: [
        $map[]
        | . as $m
        | $sizes[$m.bp] as $half
        | select($half != null)
        | ($half[0] * 2 | cm) as $length
        | ($half[1] * 2 | cm) as $width
        | ($half[2] * 2 | cm) as $height
        | {
            id: ($m.name | slug),
            name: $m.name,
            class: $m.class,
            wheels: (if $m.class == "bicycle" or $m.class == "motorbike" then 2 else 4 end),
            length_m: $length,
            width_m: $width,
            height_m: $height,
            wheelbase_m: ($length * ($m.class | ratio) | cm),
            mass_kg: (if $m.class == "bicycle" or $m.class == "motorbike" then ({bicycle: 15, motorbike: 200}[$m.class])
                      else (($length * $width * $height * 120 / 5 | round) * 5) end),
            provenance: $m.bp,
            estimated: ["wheelbase", "mass"]
          }
      ] | sort_by(.id)
    }' "$tmp" >"$out.part"
mv "$out.part" "$out"
echo "$out"
