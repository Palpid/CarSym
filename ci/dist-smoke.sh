#!/usr/bin/env bash
# Runs the Linux distribution in a clean environment, not on a clean machine:
# the tarball is extracted into a fresh directory and run without network, with
# an empty environment, a temporary HOME and XDG directories, a PATH with a few
# shell tools only and, with bwrap, with the home directory, the checkout and
# the build directory hidden. The libraries are those of this machine.
#
#   ci/dist-smoke.sh [tarball]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
repo=$PWD

fail() { echo "dist-smoke: $*" >&2 && exit 1; }

shopt -s nullglob
tarballs=(dist/carsym-*-linux-x86_64.tar.gz)
if (($# > 0)); then
  tarball=$(realpath "$1")
else
  ((${#tarballs[@]} == 1)) || fail "expected one tarball in dist/, found ${#tarballs[@]}"
  tarball=$repo/${tarballs[0]}
fi
(cd "$(dirname "$tarball")" && sha256sum -c "$(basename "$tarball").sha256")

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{extract,tools,home,data,config,cache,run,out}
tar -xzf "$tarball" -C "$work/extract"
product=$work/extract/$(basename "$tarball" .tar.gz)
[[ -x $product/carsym.x86_64 ]] || fail "no game executable in the tarball"

for tool in bash sh env sha256sum timeout cat; do
  ln -s "$(command -v "$tool")" "$work/tools/$tool"
done
cp ci/dist-assets/smoke_dist.gd "$work/tools/"

# Runs inside the sandbox. It only produces output; the checks are made outside.
cat >"$work/tools/inside.sh" <<'END'
set -euo pipefail
product=$1 work=$2
out=$work/out
for tool in cargo rustc rustup godot python3; do
  if command -v "$tool" >/dev/null; then echo "$tool is on PATH" >&2; exit 1; fi
done
cat /proc/net/dev >"$out/net"
cd "$product"
sha256sum --quiet -c SHA256SUMS

# The game as a player starts it, then the scripted drive.
timeout 120 ./carsym.x86_64 --headless --quit-after 300 >"$out/game.log" 2>&1
# The only addition to the extracted product, removed again afterwards. Without
# --quit-after: the game has to be closed by its own menu button.
printf '[autoload]\n\nDistSmoke="*%s"\n' "$work/tools/smoke_dist.gd" >override.cfg
CARSYM_SMOKE_PACKAGE=$product/ejemplos/hill-junction.carsymmap \
  timeout 120 ./carsym.x86_64 --headless >"$out/drive.log" 2>&1
printf '' >override.cfg
[[ -f $XDG_DATA_HOME/carsym/maps/hill-junction.carsymmap ]]

# The command line, with an installation of its own.
export CARSYM_DATA_DIR=$work/data/cli
./simctl doctor >"$out/doctor.json"
./simctl map validate maps/carsym-circuit.carsymmap >"$out/validate.json"
./simctl map install ejemplos/hill-junction.carsymmap >"$out/install.json"
./simctl map list >"$out/list.json"
[[ -f $CARSYM_DATA_DIR/maps/hill-junction.carsymmap ]]

requests=(
  'create_world|{"seed":1,"map":{"package":"carsym-circuit"},"vehicle":"sedan"}'
  'spawn_actor|{"session_id":"s-1","at":{"spawn_point":"salida"}}'
  'control_vehicle|{"session_id":"s-1","actor_id":1,"throttle":1.0,"gear":1}'
  'advance_simulation|{"session_id":"s-1","ticks":180}'
  'get_world_snapshot|{"session_id":"s-1"}'
)
for request in "${requests[@]}"; do
  arguments=${request#*|}
  printf '{"op":"%s",%s\n' "${request%%|*}" "${arguments#\{}"
done | ./simctl session >"$out/cli.jsonl"

# The same requests over MCP, one at a time, then an installation of its own.
export CARSYM_DATA_DIR=$work/data/mcp
coproc MCP { exec ./sim-mcp-server --root "$product" 2>"$out/mcp.err"; }
mcp_pid=$MCP_PID
id=0
send() { printf '%s\n' "$1" >&"${MCP[1]}"; }
call() {
  id=$((id + 1))
  send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"method\":\"$1\",\"params\":$2}"
  local reply
  IFS= read -r -t 60 reply <&"${MCP[0]}"
  printf '%s\n' "$reply" >>"$out/mcp.jsonl"
}
call initialize '{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"dist-smoke","version":"1"}}'
send '{"jsonrpc":"2.0","method":"notifications/initialized"}'
for request in "${requests[@]}"; do
  call tools/call "{\"name\":\"${request%%|*}\",\"arguments\":${request#*|}}"
done
call tools/call '{"name":"install_map_package","arguments":{"path":"ejemplos/hill-junction.carsymmap"}}'
call tools/call '{"name":"list_maps","arguments":{}}'
exec {MCP[1]}>&-
wait "$mcp_pid"
[[ -f $CARSYM_DATA_DIR/maps/hill-junction.carsymmap ]]
END

environment=(
  "PATH=$work/tools" "HOME=$work/home" "XDG_DATA_HOME=$work/data"
  "XDG_CONFIG_HOME=$work/config" "XDG_CACHE_HOME=$work/cache" "XDG_RUNTIME_DIR=$work/run"
  LANG=C.UTF-8
)
command=("$work/tools/bash" "$work/tools/inside.sh" "$product" "$work")

# What the product must not be able to reach. Only existing directories can be
# covered, and the sandbox gets the work directory back afterwards.
hidden=(/tmp "$HOME" "$repo")
[[ -n ${CARGO_TARGET_DIR:-} ]] && hidden+=("$CARGO_TARGET_DIR")
if command -v bwrap >/dev/null && bwrap --ro-bind / / --unshare-net true 2>/dev/null; then
  isolation="bwrap: no network; home, checkout, /tmp and build directory hidden"
  sandbox=(bwrap --ro-bind / / --dev /dev --proc /proc --unshare-net --unshare-pid --die-with-parent)
  for directory in "${hidden[@]}"; do
    [[ -d $directory ]] && sandbox+=(--tmpfs "$directory")
  done
  sandbox+=(--bind "$work" "$work" --chdir "$work")
elif command -v unshare >/dev/null && unshare -rn true 2>/dev/null; then
  isolation="unshare: no network; the file system of this machine stays visible"
  sandbox=(unshare -rn)
else
  fail "neither bwrap nor unshare can remove the network here"
fi
echo "isolation: $isolation"

if ! timeout 600 "${sandbox[@]}" env -i "${environment[@]}" "${command[@]}"; then
  for log in "$work"/out/*; do
    printf '== %s\n%s\n' "${log##*/}" "$(<"$log")" >&2
  done
  fail "a command failed inside the sandbox"
fi

out=$work/out
interfaces=$(rg -c ':' "$out/net")
[[ $interfaces == 1 ]] && rg -q '^\s*lo:' "$out/net" || fail "the sandbox has a network"
for log in game.log drive.log; do
  if rg 'SCRIPT ERROR|^ERROR:' "$out/$log"; then fail "errors in $log"; fi
done
rg -qx 'DIST SMOKE OK' "$out/drive.log" || { cat "$out/drive.log" && fail "the drive did not finish"; }
rg '^ok (W moves|installs)' "$out/drive.log"

python3 -I - "$out" <<'END'
import json, sys
from pathlib import Path

out = Path(sys.argv[1])
lines = lambda name: [json.loads(line) for line in (out / name).read_text().splitlines()]
one = lambda name: lines(name)[0]

for name in ["doctor.json", "validate.json", "install.json", "list.json"]:
    assert one(name)["ok"], (name, one(name))
assert one("doctor.json")["result"]["healthy"]
maps = lambda result: [entry["id"] for entry in result["maps"]]
assert maps(one("list.json")["result"]) == ["carsym-circuit", "hill-junction"]

cli = lines("cli.jsonl")
assert len(cli) == 5 and all(reply["ok"] for reply in cli), cli
mcp = lines("mcp.jsonl")[1:]
assert len(mcp) == 7 and not any(reply["result"].get("isError") for reply in mcp), mcp
results = [reply["result"]["structuredContent"] for reply in mcp]
snapshot = cli[4]["result"]
assert results[4] == snapshot, "CLI and MCP snapshots differ"
assert maps(results[6]) == ["carsym-circuit", "hill-junction"]
x = snapshot["snapshot"]["entities"][0]["pose"]["x"]
assert x > 12.0, snapshot
print(f"simctl and MCP: same snapshot on carsym-circuit, car at x = {x:.2f} m; install works")
END

echo "PASSED: clean environment (not a clean machine)"
