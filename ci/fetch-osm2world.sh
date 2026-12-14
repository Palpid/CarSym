#!/usr/bin/env bash
# Fetch OSM2World (https://github.com/tordanik/OSM2World, MIT) into data/raw/tools/ (git-ignored).
# Offline 3D city generator for the city-visuals spike (docs/CITY_VISUALS.md). Idempotent:
# a zip that is already there with the pinned SHA-256 is not downloaded again.
#
#   ci/fetch-osm2world.sh                 pinned snapshot 0.5.0-SNAPSHOT (default)
#   OSM2WORLD_VERSION=0.4.0 ci/fetch-osm2world.sh    last tagged release (older, see docs)
#
# The project publishes no tags or GitHub releases; the download page
# https://osm2world.org/download/ links a moving "latest" zip and a fixed 0.4.0 zip.
# "latest" is therefore pinned by content (SHA-256 and size below, Last-Modified
# 2026-11-11, jar manifest version 0.5.0-SNAPSHOT); if the site rotates it, this fails
# on the checksum and a person decides whether to re-pin.
#
# Needs a JVM (`java -version`; the build used OpenJDK 27, the jar is built for Java 25).
# Unzipping into the default directory is slow on a loaded disk: set OSM2WORLD_DIR to a
# tmpfs path (for example /dev/shm/osm2world) to unpack there instead.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="${OSM2WORLD_VERSION:-0.5.0-SNAPSHOT}"
case "$version" in
  0.5.0-SNAPSHOT)
    url="https://osm2world.org/download/files/latest/OSM2World-latest-bin.zip"
    sha256="c658cdc3c8c2afc5334acf548b4fa4f37f8d10fef8b3281f77fce982e30daff1"
    bytes=472703603 ;;
  0.4.0)
    url="https://osm2world.org/download/files/0.4.0/OSM2World-0.4.0-bin.zip"
    sha256="c05b37920d29c26710a06e30c170ca62e5e8ea653cccbbb3243dfc7e5d20b899"
    bytes=452089567 ;;
  *) echo "unknown OSM2WORLD_VERSION ${version} (0.5.0-SNAPSHOT or 0.4.0)" >&2; exit 2 ;;
esac

dl="${root}/data/raw/tools/dl"
zip="${dl}/OSM2World-${version}-bin.zip"
dir="${OSM2WORLD_DIR:-${root}/data/raw/tools/osm2world-${version}}"
sha_of() { sha256sum "$1" | awk '{print $1}'; }

command -v java >/dev/null || { echo "error: no JVM (java) on PATH; install a JDK 17+ yourself" >&2; exit 1; }

mkdir -p "$dl"
if [[ ! -f "$zip" || "$(sha_of "$zip")" != "$sha256" ]]; then
  tmp="$(mktemp "${dl}/.osm2world.XXXXXX")"
  trap 'rm -f "$tmp"' EXIT
  echo "fetching ${url}"
  curl --fail --silent --show-error --location --proto '=https' --max-filesize 600000000 -o "$tmp" "$url"
  if [[ "$(sha_of "$tmp")" != "$sha256" ]]; then
    echo "error: checksum mismatch for ${url}" >&2
    echo "       got      $(sha_of "$tmp")" >&2
    echo "       expected ${sha256}" >&2
    exit 1
  fi
  chmod 644 "$tmp"
  mv "$tmp" "$zip"
  trap - EXIT
fi
echo "zip ok: ${zip} (sha256 ${sha256})"

if [[ ! -f "${dir}/OSM2World.jar" ]]; then
  mkdir -p "$dir"
  unzip -q -o "$zip" -d "$dir"
fi
echo "ok: ${dir}/OSM2World.jar"
