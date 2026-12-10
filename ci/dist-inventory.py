#!/usr/bin/env python3
"""Licence texts, notices and SBOM of the Linux distribution.

Used by ci/package-linux.sh. The crate list comes from `cargo tree` over the
three shipped binaries. It fails on a crate without a licence or with a licence
outside the policy below, and on a linked crate for which no licence text can be
included. Crates that only run while building are listed too; a missing text in
one of those is reported but does not fail, because none of it is shipped.
"""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

TRIPLE = "x86_64-unknown-linux-gnu"
# Shipped file -> cargo package that produces it.
BINARIES = {
    "libgodot_bridge.so": "godot-bridge",
    "simctl": "simctl",
    "sim-mcp-server": "mcp-server",
}
# In order of preference when an expression offers a choice.
PERMISSIVE = ["Apache-2.0", "MIT", "Zlib", "Unlicense", "Unicode-3.0"]
# The network prototype is not part of the game package. Its crates and the
# ones it pulls in (QUIC, TLS, iroh) must not show up in what is shipped.
NETWORK_PACKAGES = {"sim-net", "p2p-demo", "iroh", "iroh-relay", "noq", "noq-proto", "rustls"}
# File-level copyleft, accepted for the crates of godot-rust only.
WEAK_COPYLEFT = "MPL-2.0"
PROJECT_LICENCE = "LicenseRef-CarSym-Unreleased"
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)


def run(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def tree(edges, packages):
    """The (name, version) pairs that `cargo tree` reports."""
    arguments = ["cargo", "tree", "--locked", "--target", TRIPLE, "--edges", edges]
    arguments += ["--prefix", "none", "--format", "{p}"]
    for package in packages:
        arguments += ["--package", package]
    found = set()
    for line in run(*arguments).splitlines():
        words = line.split()
        if len(words) >= 2:
            found.add((words[0], words[1].removeprefix("v")))
    return found


def choose(expression, allowed):
    """The licences taken from an SPDX expression, or None if it cannot be met."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))
    position = 0

    def peek():
        return tokens[position] if position < len(tokens) else None

    def take():
        nonlocal position
        position += 1
        return tokens[position - 1]

    def either():
        options = [both()]
        while peek() == "OR":
            take()
            options.append(both())
        usable = [option for option in options if option is not None]
        rank = lambda option: [allowed.index(name) for name in option]
        return min(usable, key=rank) if usable else None

    def both():
        parts = [term()]
        while peek() == "AND":
            take()
            parts.append(term())
        if any(part is None for part in parts):
            return None
        return [name for part in parts for name in part]

    def term():
        token = take()
        if token == "(":
            inner = either()
            take()
            return inner
        if peek() == "WITH":
            take()
            token = f"{token} WITH {take()}"
        return [token] if token in allowed else None

    return either()


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--godot-template", required=True, type=Path)
    parser.add_argument("--godot-version", required=True)
    parser.add_argument("--godot-editor", required=True)
    parser.add_argument("--property", action="append", default=[], metavar="NAME=VALUE")
    arguments = parser.parse_args()

    metadata = json.loads(
        run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TRIPLE)
    )
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    lock = tomllib.loads(Path("Cargo.lock").read_text())
    checksums = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}

    linked = {
        binary: tree("normal,no-proc-macro", [package]) for binary, package in BINARIES.items()
    }
    everything = tree("normal,build", BINARIES.values())
    networked = sorted(name for name, _ in everything if name in NETWORK_PACKAGES)
    if networked:
        sys.exit(f"network crates reached a shipped binary: {', '.join(networked)}")

    licences = arguments.output / "licenses"
    common = licences / "common"
    common.mkdir(parents=True)
    for text in sorted(Path("ci/licenses").glob("*.txt")):
        shutil.copyfile(text, common / text.name)

    rows, components, problems = [], [], []
    for key in sorted(everything):
        package = packages.get(key)
        if package is None:
            problems.append(f"{key[0]} {key[1]}: not in cargo metadata")
            continue
        name, version = key
        users = [binary for binary, crates in linked.items() if key in crates]
        component = {
            "type": "library",
            "name": name,
            "version": version,
            "scope": "required" if users else "excluded",
            "properties": [{"name": "carsym:linkedInto", "value": " ".join(users) or "build only"}],
        }
        if package["source"] is None:
            component["licenses"] = [{"license": {"name": PROJECT_LICENCE}}]
            components.append(component)
            continue

        expression = package["license"]
        allowed = list(PERMISSIVE)
        if name == "godot" or name.startswith("godot-") or name == "gdextension-api":
            allowed.append(WEAK_COPYLEFT)
        taken = choose(expression, allowed) if expression else None
        if taken is None:
            problems.append(f"{name} {version}: missing or unaccepted licence: {expression!r}")
            continue

        source = Path(package["manifest_path"]).parent
        files = sorted(f for f in source.iterdir() if f.is_file() and LICENCE_FILE.match(f.name))
        if package.get("license_file"):
            files.append(source / package["license_file"])
        destination = licences / "crates" / f"{name}-{version}"
        destination.mkdir(parents=True)
        for file in files:
            shutil.copyfile(file, destination / file.name)
        if not any(not f.name.upper().startswith("NOTICE") for f in files):
            missing = [t for t in taken if not (common / f"{t}.txt").is_file()]
            if missing and users:
                problems.append(f"{name} {version}: no licence text for {missing}")
                continue
            if missing:
                print(f"note: build-only crate {name} {version} publishes no {missing} text")
            references = [f"../../common/{t}.txt" for t in taken if t not in missing]
            holders = ", ".join(package["authors"]) or "its authors"
            (destination / "LICENCE-REFERENCE.txt").write_text(
                f"The published package of {name} {version} carries no licence file.\n"
                f"Licence expression: {expression}\n"
                f"Text: {', '.join(references) or 'see the source below'}\n"
                f"Authors: {holders}\n"
                f"Source: {package['repository']}\n"
            )

        download = f"https://crates.io/api/v1/crates/{name}/{version}/download"
        component["purl"] = f"pkg:cargo/{name}@{version}"
        component["licenses"] = [{"expression": expression.replace("/", " OR ")}]
        component["externalReferences"] = [{"type": "distribution", "url": download}]
        if checksums.get(key):
            component["hashes"] = [{"alg": "SHA-256", "content": checksums[key]}]
        components.append(component)
        rows.append((name, version, expression, " ".join(users) or "solo compilación"))

    if problems:
        sys.exit("licence problems:\n  " + "\n  ".join(problems))

    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    rustc = run("rustc", "--version").strip()
    (licences / "rust-std").mkdir()
    shutil.copyfile(
        sysroot / "share/doc/rust/COPYRIGHT-library.html",
        licences / "rust-std" / "COPYRIGHT-library.html",
    )

    mpl = [row for row in rows if WEAK_COPYLEFT in row[2]]
    lines = [
        "# Avisos de terceros",
        "",
        f"CarSym {arguments.version}. Generado por `ci/package-linux.sh`.",
        "El código y el contenido propios no tienen licencia elegida "
        f"(`{PROJECT_LICENCE}`).",
        "",
        "## Godot Engine",
        "",
        f"`carsym.x86_64` es la plantilla de exportación oficial {arguments.godot_version} "
        "(MIT). Su licencia y las de sus componentes están en `godot/COPYRIGHT.txt`, "
        f"obtenida del editor {arguments.godot_editor} de esa misma versión.",
        "",
        "## Biblioteca estándar de Rust",
        "",
        f"Enlazada en los tres binarios ({rustc}). Véase `rust-std/COPYRIGHT-library.html`.",
        "",
        "## Código bajo MPL-2.0 (godot-rust)",
        "",
        "`libgodot_bridge.so` contiene godot-rust sin modificar, bajo la Mozilla Public "
        "License 2.0 (`common/MPL-2.0.txt`). El código fuente de esas versiones se obtiene en "
        "https://github.com/godot-rust/gdext o en las direcciones siguientes:",
        "",
    ]
    lines += [
        f"- {name} {version}: https://crates.io/api/v1/crates/{name}/{version}/download"
        for name, version, _, _ in mpl
    ]
    lines += [
        "",
        "## Crates de Rust",
        "",
        "Cada una tiene sus textos en `crates/<nombre>-<versión>/`. Cuando se ofrece elegir, "
        "se toma Apache-2.0 y, si no está, MIT. \"Solo compilación\" son macros y generadores "
        "que no se enlazan como biblioteca.",
        "",
        "| Crate | Versión | Licencia (SPDX) | Enlazado en |",
        "|---|---|---|---|",
    ]
    lines += [f"| {n} | {v} | {licence} | {users} |" for n, v, licence, users in rows]
    (licences / "AVISOS.md").write_text("\n".join(lines) + "\n")

    components.append(
        {
            "type": "application",
            "name": "godot-export-template-linux-release-x86_64",
            "version": arguments.godot_version,
            "licenses": [{"license": {"id": "MIT"}}],
            "hashes": [{"alg": "SHA-256", "content": sha256(arguments.godot_template)}],
        }
    )
    components.append(
        {
            "type": "library",
            "name": "rust-std",
            "version": rustc,
            "licenses": [{"expression": "MIT OR Apache-2.0"}],
        }
    )
    for package in sorted(arguments.output.glob("*/*.carsymmap")):
        components.append(
            {
                "type": "data",
                "name": str(package.relative_to(arguments.output)),
                "licenses": [{"license": {"name": PROJECT_LICENCE}}],
                "hashes": [{"alg": "SHA-256", "content": sha256(package)}],
            }
        )

    properties = {"carsym:commit": arguments.commit, "carsym:godotEditor": arguments.godot_editor}
    properties["carsym:rustc"] = rustc
    properties.update(item.split("=", 1) for item in arguments.property)
    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": "carsym",
                "version": arguments.version,
                "licenses": [{"license": {"name": PROJECT_LICENCE}}],
            },
            "properties": [{"name": k, "value": v} for k, v in properties.items()],
        },
        "components": components,
    }
    (arguments.output / "sbom.cdx.json").write_text(json.dumps(sbom, indent=2) + "\n")
    print(f"{len(rows)} third-party crates, {len(mpl)} under {WEAK_COPYLEFT}")


if __name__ == "__main__":
    main()
