#!/usr/bin/env bash
# Local CI: formatting, lints and tests, including the dependency firewall, the
# headless Godot checks and gauntlet G01.
#
# Without Godot the checks that need it are listed as SKIPPED at the end, and
# with CI set that fails the run: a pipeline must not pass without them.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo fmt --all --check
ci/check-network-isolation.sh
# Every shipped asset has a record and none is restricted or pending (docs/ASSETS_MANIFEST.md).
ci/check-assets-manifest.sh --self-test
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked

skipped=()
# The core never needs Godot; the checks of the GUI do.
if command -v "${GODOT:-godot}" >/dev/null; then
  ci/godot-smoke.sh
else
  skipped+=("ci/godot-smoke.sh: godot not found, the GDExtension was not exercised in Godot")
fi

# Its own target directory, kept so that the next run does not start from nothing.
target=${CARGO_TARGET_DIR:-$PWD/target}
G01_TARGET_DIR=${G01_TARGET_DIR:-$target/g01} ci/g01-delete-godot.sh

if ((${#skipped[@]} > 0)); then
  printf 'SKIPPED: %s\n' "${skipped[@]}"
  if [[ -n ${CI:-} && ${CI:-} != 0 && ${CI:-} != false ]]; then
    echo "FAIL: ${#skipped[@]} check(s) skipped under CI" >&2
    exit 1
  fi
  echo "PASSED, with ${#skipped[@]} check(s) skipped"
else
  echo "PASSED: every check ran"
fi
