#!/usr/bin/env bash
# Fetch the CC0 ambientCG texture zips listed in assets/city-visuals/cc0-textures.json into
# $CITY_DIR/cc0/ (default data/raw/city/cc0/, git-ignored), checking each SHA-256. One polite request per file.
# Idempotent. Licences and hashes: docs/CITY_VISUALS.md.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 -I "${root}/apps/city-visuals/fetch_textures.py" "${root}" "$@"
