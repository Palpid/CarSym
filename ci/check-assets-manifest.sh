#!/usr/bin/env bash
# Fails if a distributed asset is not cleared, or if the manifest and the tree
# disagree (assets/assets-manifest.json; docs/ASSETS_MANIFEST.md).
#
#   ci/check-assets-manifest.sh                 check the manifest of this checkout
#   ci/check-assets-manifest.sh --update-hashes rewrite derived_sha256, then check
#   ci/check-assets-manifest.sh --self-test     also run the negative tests
#
# Needs python3 only; it reads files and downloads nothing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

command -v python3 >/dev/null || { echo "check-assets-manifest: python3 not found" >&2; exit 1; }

self_test=0
args=()
for argument in "$@"; do
  if [[ $argument == --self-test ]]; then self_test=1; else args+=("$argument"); fi
done

python3 -I ci/check-assets-manifest.py "${args[@]}"
if ((self_test)); then
  python3 -I tests/assets-manifest/test_check_assets_manifest.py
fi
