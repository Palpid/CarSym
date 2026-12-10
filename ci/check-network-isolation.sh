#!/usr/bin/env bash
# The core, the interfaces and the game package must not reach the network
# crates of the P2P prototype (sim-net, p2p-demo, iroh and what iroh pulls in).
#
# This is the same rule as the dependency firewall in tests/architecture, checked
# here with `cargo tree` on one package at a time so that the answer does not
# depend on how Cargo unifies features across the workspace.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

network='iroh|iroh-base|iroh-relay|iroh-tickets|noq|noq-proto|rustls|sim-net|p2p-demo'
status=0
for package in sim-core sim-physics sim-api sim-map sim-assets sim-replay sim-traffic osm2xodr simctl mcp-server; do
  reached=$(cargo tree --locked -p "$package" --edges normal,build,dev --target all \
    --prefix none --format '{p}' | awk '{print $1}' | sort -u)
  while read -r name; do
    if [[ $name =~ ^($network)$ ]]; then
      echo "FAIL: $package reaches the network crate $name" >&2
      status=1
    fi
  done <<<"$reached"
done
# The prototype itself must reach iroh, or this check would pass by looking at nothing.
prototype=$(cargo tree --locked -p sim-net --prefix none --format '{p}' | awk '{print $1}' | sort -u)
if [[ $'\n'$prototype$'\n' != *$'\n'iroh$'\n'* ]]; then
  echo "FAIL: sim-net no longer reaches iroh; the check is not looking at the right thing" >&2
  status=1
fi
exit "$status"
