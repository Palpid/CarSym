#!/usr/bin/env bash
# Gauntlet G01: delete the bridge and the Godot project from a copy of the
# repository, then build and test what is left and run a scenario headless.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

copy=$(mktemp -d)
trap 'rm -rf "$copy"' EXIT

tree=$copy/repo
mkdir -p "$tree" "$copy/shim"
# The files get the current time: with a target directory that is kept, cargo must
# rebuild the workspace rather than reuse binaries that point at an older copy.
git ls-files -z --cached --others --exclude-standard -- \
  Cargo.toml Cargo.lock rust-toolchain.toml apps assets crates tests docs ci |
  tar --null --files-from=- --create --file=- |
  tar --extract --touch --file=- --directory="$tree"

cd "$tree"
rm -rf crates/godot-bridge apps/godot-project
sed -i '\|"crates/godot-bridge",|d' Cargo.toml

# Anything that still tries to run Godot fails loudly.
printf '#!/bin/sh\necho "G01: godot must not be run" >&2\nexit 97\n' >"$copy/shim/godot"
chmod +x "$copy/shim/godot"
export PATH=$copy/shim:$PATH GODOT=$copy/shim/godot
export CARGO_TARGET_DIR=${G01_TARGET_DIR:-$copy/target}
unset DISPLAY WAYLAND_DISPLAY

# Resolving again drops the removed packages from the lock file.
cargo metadata --offline --format-version 1 >/dev/null
if rg -n '^name = "(godot|gdext)' Cargo.lock; then
  echo "G01 FAIL: Godot is still in the dependency graph" >&2
  exit 1
fi

cargo test --workspace --offline

cargo build --offline -p simctl -p mcp-server
reply=$(cd tests/fixtures && env -i "$CARGO_TARGET_DIR/debug/simctl" scenario run scenarios/two_cars.json)
if [[ $reply != *'"ok":true'* ]]; then
  echo "G01 FAIL: $reply" >&2
  exit 1
fi
echo "G01 PASS: core, CLI and MCP build, test and run without Godot"
