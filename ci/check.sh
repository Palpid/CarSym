#!/usr/bin/env bash
# Local CI: formatting, lints and tests, including the dependency firewall, and
# the headless Godot checks where Godot is installed.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked

# The core never needs Godot; the checks of the GUI do.
if command -v "${GODOT:-godot}" >/dev/null; then
  ci/godot-smoke.sh
else
  echo "SKIPPED: godot not found, the GDExtension was not exercised in Godot"
fi
