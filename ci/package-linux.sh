#!/usr/bin/env bash
# Builds the offline Linux distribution: dist/carsym-<version>-linux-x86_64.tar.gz.
#
# Needs cargo, python3, fd, rg, binutils and a Godot 4.7 editor with the Linux
# x86_64 release export template installed. Nothing is downloaded.
#
#   GODOT             editor binary (default: godot)
#   GODOT_TEMPLATES   export templates directory
#                     (default: $XDG_DATA_HOME/godot/export_templates)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
repo=$PWD

fail() { echo "package-linux: $*" >&2 && exit 1; }

godot=${GODOT:-godot}
for tool in "$godot" cargo python3 fd rg objdump readelf tar gzip sha256sum; do
  command -v "$tool" >/dev/null || fail "$tool not found"
done
[[ $(uname -sm) == "Linux x86_64" ]] || fail "only a Linux x86_64 host is supported"

# A public package must not include an asset that is not cleared.
ci/check-assets-manifest.sh || fail "the assets manifest does not allow this package"

triple=x86_64-unknown-linux-gnu
read -r version target < <(cargo metadata --locked --no-deps --format-version 1 | python3 -I -c '
import json, sys
metadata = json.load(sys.stdin)
version = next(p["version"] for p in metadata["packages"] if p["name"] == "simctl")
print(version, metadata["target_directory"])')
commit=$(git rev-parse --short=12 HEAD)
[[ -z $(git status --porcelain) ]] || commit+=-dirty
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}

godot_editor=$("$godot" --version)
godot_version=$(rg -o '^[0-9.]+\.[a-z]+[0-9]*' <<<"$godot_editor")
templates=${GODOT_TEMPLATES:-${XDG_DATA_HOME:-$HOME/.local/share}/godot/export_templates}
template=$templates/$godot_version/linux_release.x86_64
[[ -f $template ]] || fail "export template not found: $template"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
name=carsym-$version-linux-x86_64
out=$stage/$name
mkdir -p "$out/maps" "$out/ejemplos" "$out/licenses/godot"

# No symbols, no debug information and no paths of this machine in the binaries.
# The last matching prefix wins, so the general ones come first.
sysroot=$(rustc --print sysroot)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
flags=(
  "--remap-path-prefix=$HOME=/home"
  "--remap-path-prefix=$cargo_home=/cargo"
  "--remap-path-prefix=$sysroot=/rust"
  "--remap-path-prefix=$repo=/carsym"
  "--remap-path-prefix=$target=/target"
)
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f' && echo "${flags[*]}")
export CARGO_ENCODED_RUSTFLAGS
export CARGO_PROFILE_RELEASE_STRIP=symbols CARGO_PROFILE_RELEASE_DEBUG=0

ci/build-godot-bridge.sh release linux
cargo build --locked --release --target "$triple" -p simctl -p mcp-server

# Export a copy of the project that holds only what ships: no tests, no editor
# cache of the checkout and no debug or Android libraries.
project=$stage/project
mkdir -p "$project/bin" "$project/.godot"
while IFS= read -r file; do
  cp "$file" "$project/${file#apps/godot-project/}"
done < <(git ls-files --cached --others --exclude-standard -- 'apps/godot-project/*' \
  ':!apps/godot-project/tests' ':!apps/godot-project/sim_bridge.gdextension')
cp apps/godot-project/bin/linux-x86_64/release/libgodot_bridge.so "$project/bin/"
# The editor that exports is a debug host: it loads the release library too.
cat >"$project/sim_bridge.gdextension" <<'END'
[configuration]

entry_symbol = "gdext_rust_init"
compatibility_minimum = 4.7

[libraries]

linux.debug.x86_64 = "res://bin/libgodot_bridge.so"
linux.release.x86_64 = "res://bin/libgodot_bridge.so"
END
printf 'res://sim_bridge.gdextension\n' >"$project/.godot/extension_list.cfg"

# An editor profile of its own, with only the export templates.
mkdir -p "$stage/home" "$stage/data/godot" "$stage/config" "$stage/cache"
ln -s "$(realpath "$templates")" "$stage/data/godot/export_templates"
run_godot() {
  local log=$stage/godot.log status=0
  env HOME="$stage/home" XDG_DATA_HOME="$stage/data" XDG_CONFIG_HOME="$stage/config" \
    XDG_CACHE_HOME="$stage/cache" timeout 300 "$@" >"$log" 2>&1 || status=$?
  # Godot exits 0 after some failures, so the log is checked as well.
  if ((status != 0)) || rg -q 'SCRIPT ERROR|^ERROR:' "$log"; then
    printf '%s\n' "$(<"$log")" >&2
    fail "failed (exit $status): $*"
  fi
}
run_godot "$godot" --headless --path "$project" --import
run_godot "$godot" --headless --path "$project" --export-release Linux "$out/carsym.x86_64"
for file in carsym.x86_64 carsym.pck libgodot_bridge.so; do
  [[ -s $out/$file ]] || fail "the export did not produce $file"
done

release=$target/$triple/release
cp "$release/simctl" "$release/sim-mcp-server" "$out/"
# The official release template ignores --script, so the editor writes the
# notices; the engine's copyright list comes from the same source release.
run_godot "$godot" --headless --path "$project" --script "$repo/ci/dist-assets/godot_notices.gd" \
  -- "$out/licenses/godot/COPYRIGHT.txt"
[[ -s $out/licenses/godot/COPYRIGHT.txt ]] || fail "no Godot notices"

"$out/simctl" map pack assets/maps/carsym-circuit "$out/maps/carsym-circuit.carsymmap" >/dev/null
"$out/simctl" map pack tests/fixtures/packages/hill "$out/ejemplos/hill-junction.carsymmap" >/dev/null

binaries=(carsym.x86_64 libgodot_bridge.so simctl sim-mcp-server)
glibc_of() {
  objdump -T "$1" | rg -o 'GLIBC_([0-9]+(\.[0-9]+)+)' -r '$1' | sort -Vu | tail -n 1
}
properties=()
glibc_all=()
for file in "${binaries[@]}"; do
  needed=$(glibc_of "$out/$file")
  echo "glibc >= $needed: $file"
  glibc_all+=("$needed")
  properties+=(--property "carsym:glibc:$file=$needed")
done
glibc=$(printf '%s\n' "${glibc_all[@]}" | sort -V | tail -n 1)

sed -e "s/@VERSION@/$version/g" -e "s/@COMMIT@/$commit/g" -e "s/@GLIBC@/$glibc/g" \
  ci/dist-assets/LEEME.txt >"$out/LEEME.txt"
python3 -I ci/dist-inventory.py --output "$out" --version "$version" --commit "$commit" \
  --godot-template "$template" --godot-version "$godot_version" --godot-editor "$godot_editor" \
  "${properties[@]}"

# What must not ship.
for file in libgodot_bridge.so simctl sim-mcp-server; do
  if readelf -SW "$out/$file" | rg -q '\.debug_|\.symtab'; then
    fail "$file still has symbols or debug information"
  fi
done
for path in "$repo" "$HOME" "$target" "$stage"; do
  if found=$(rg --text --fixed-strings --files-with-matches --no-ignore --hidden -- "$path" "$out"); then
    fail "a path of this machine ($path) is in: $found"
  fi
done
forbidden=$(cd "$out" && fd --hidden --no-ignore -i '(^\.env|\.pem$|\.key$|\.pdb$|\.dwp$|\.gd$|carla|town[0-9])' .)
[[ -z $forbidden ]] || fail "unexpected files: $forbidden"

fd --hidden --no-ignore -t f . "$out" -x chmod 644
fd --hidden --no-ignore -t d . "$out" -x chmod 755
chmod 755 "$out" "${binaries[@]/#/$out/}"
(cd "$out" && fd --hidden --no-ignore -t f --strip-cwd-prefix . | LC_ALL=C sort |
  xargs -d '\n' sha256sum >"$stage/SHA256SUMS")
install -m 644 "$stage/SHA256SUMS" "$out/SHA256SUMS"

mkdir -p dist
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner --format=gnu \
  -C "$stage" -cf - "$name" | gzip -n -9 >"dist/$name.tar.gz"
(cd dist && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")

echo "glibc minimum: $glibc"
echo "dist/$name.tar.gz ($(du -h "dist/$name.tar.gz" | cut -f1), commit $commit)"
