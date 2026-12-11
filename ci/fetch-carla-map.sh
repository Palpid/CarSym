#!/usr/bin/env bash
# Fetch the CARLA Town05 OpenDRIVE file into data/raw/carla/ (gitignored).
# Idempotent: if the file is already there with the pinned SHA-256, nothing is downloaded.
# See docs/CARLA_IMPORT.md for provenance, licence and the known version caveat.
set -euo pipefail

# Official CARLA-org repository, pinned to an immutable commit (not a branch).
SRC_REPO="carla-simulator/scenario_runner"
SRC_COMMIT="68842007976396e862268563ef4bfefaa229dab9"
SRC_PATH="srunner/scenic/assets/Town05.xodr"
URL="https://raw.githubusercontent.com/${SRC_REPO}/${SRC_COMMIT}/${SRC_PATH}"
EXPECTED_SHA256="7edc53b0be840e177598da7a4ed9571146d7b2595ce280d154c90f92e8a48851"
EXPECTED_BYTES=4651162

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir="${root}/data/raw/carla"
out="${out_dir}/Town05.xodr"

sha_of() { sha256sum "$1" | awk '{print $1}'; }

if [[ -f "$out" && "$(sha_of "$out")" == "$EXPECTED_SHA256" ]]; then
  echo "ok: ${out} already present (sha256 ${EXPECTED_SHA256})"
  exit 0
fi

mkdir -p "$out_dir"
tmp="$(mktemp "${out_dir}/.Town05.XXXXXX")"
trap 'rm -f "$tmp"' EXIT

echo "fetching ${URL}"
curl --fail --silent --show-error --location --proto '=https' --max-filesize 20000000 -o "$tmp" "$URL"

actual_bytes="$(wc -c <"$tmp" | tr -d ' ')"
actual_sha="$(sha_of "$tmp")"
if [[ "$actual_bytes" != "$EXPECTED_BYTES" || "$actual_sha" != "$EXPECTED_SHA256" ]]; then
  echo "error: checksum mismatch (bytes ${actual_bytes}, sha256 ${actual_sha})" >&2
  echo "       expected bytes ${EXPECTED_BYTES}, sha256 ${EXPECTED_SHA256}" >&2
  exit 1
fi

chmod 644 ""
mv "" ""
trap - EXIT
echo "ok: wrote ${out} (${actual_bytes} bytes, sha256 ${actual_sha})"
