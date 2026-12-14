#!/usr/bin/env python3
"""Checks assets/assets-manifest.json: the per-asset provenance and clearance record.

Used by ci/check-assets-manifest.sh (and so by ci/check.sh and ci/package-linux.sh).
It fails when:

* the manifest does not follow its schema (unknown, missing or mistyped fields,
  duplicate keys, bad enum values, not in canonical order and layout);
* the SHA-256 of a `derived_file` differs from the file;
* a file under assets/ has neither a record nor an `excluded` entry, or a file
  that the distribution ships (a directory packed by ci/package-linux.sh, or a
  file embedded with include_str!/include_bytes! in a crate or app) has no record;
* `ships_in_distribution` disagrees with what is really shipped, or a shipped
  record is `restricted`, `pending_verification` or has unknown third-party content;
* any text of the manifest looks like a quoted letter (the authorizations are
  kept outside the repository and never pasted);
* the export could carry local art: `data/raw/` is not git-ignored, the export preset does not
  exclude `*.carsymart`, a link or art package sits inside apps/godot-project, or
  ci/package-linux.sh names `data/raw` or loses its filter on CARLA and town file names;
* restricted local-only vehicle art (`vehicles*.carsymart`, third-party content `yes_trademarks`)
  could be distributed: such a file exists outside `data/raw/` (in an export directory such as
  `dist/`, in apps/godot-project, anywhere in the tree), an export preset includes or names it, or
  ci/package-linux.sh names it; a record with `yes_trademarks` content that is not `restricted`
  and not-shipping;
* a user-facing field names a vehicle maker or model (same word list as
  crates/sim-assets/tests/catalogue.rs).

`--update-hashes` rewrites the manifest in canonical form with the hashes of the
files on disk; it does not change any other field. A manifest is a record of what
is known, not legal advice (docs/ASSETS_MANIFEST.md).
"""

import argparse
import fnmatch
import hashlib
import json
import os
import re
import sys
from pathlib import Path

SCHEMA_VERSION = 1
MANIFEST = "assets/assets-manifest.json"
PACKAGE_SCRIPT = "ci/package-linux.sh"
EXPORT_PRESETS = "apps/godot-project/export_presets.cfg"
GODOT_PROJECT = "apps/godot-project"
BRANDS_FILE = "crates/sim-assets/tests/catalogue.rs"
# The local-only vehicle art package (docs/ART_PACKAGE.md, "Vehicle package").
VEHICLE_ART = "vehicles*.carsymart"
# Directories never searched for stray vehicle art: git data, build output, and the one
# place the package belongs.
VEHICLE_ART_SKIP = {".git", "target", "node_modules", ".godot"}
# City visuals built with the local CARLA textures (docs/CITY_VISUALS.md, preset `local-carla`):
# every file or directory with this in its name is for personal local use and may exist only
# below data/raw/. The public (cc0) preset never carries the word.
CITY_LOCAL_ART = "*local-carla*"
# A built OSM city (`ci/build-city.sh`, the Godot node `city_visuals.gd`) is generated local data, of
# either style: a `*.carsymcity` file anywhere outside data/raw/, or a `city-*.glb` in the Godot project
# (the export is a copy of it), or in an export preset or the packaging script, is a defect.
CITY_FILES = ("*.carsymcity", "city-*.glb")

FIELDS = [
    "asset_id",
    "kind",
    "source",
    "source_sha256",
    "derived_file",
    "derived_sha256",
    "licence",
    "attribution",
    "third_party_content",
    "redistribution",
    "evidence",
    "status",
    "ships_in_distribution",
]
KINDS = {
    "road_network", "map_package", "map_metadata", "licence_text", "vehicle_data", "content_inventory",
    "art_extract", "texture_set",
}
THIRD_PARTY = {"none_in_package", "identifiers_only", "present_licensed", "unknown", "yes_trademarks"}
REDISTRIBUTION = {"cleared", "attribution_required", "restricted", "pending_verification"}
STATUSES = {"documented", "open"}
BLOCKING = {"restricted", "pending_verification"}
# Fields a person reads: scanned for maker and model names.
USER_FACING = ["asset_id", "kind", "licence", "attribution", "third_party_content", "evidence"]

SHA256 = re.compile(r"[0-9a-f]{64}")
ASSET_ID = re.compile(r"[a-z0-9][a-z0-9._-]*")
SPDX_ID = r"[A-Za-z0-9][A-Za-z0-9.+-]*(?::[A-Za-z0-9.+-]+)?"
SPDX = re.compile(rf"\(*{SPDX_ID}\)*(?: (?:AND|OR|WITH) \(*{SPDX_ID}\)*)*")
# What a pasted letter looks like. The letters themselves never enter the repository.
LETTER = [
    (r"Dear\s+David", re.I),
    (r"CARLA\s+Project\s+Team", re.I),
    (r"\bDear\s+[A-Z][a-z]+\b", 0),
    (r"\b(?:Kind|Best|Warm)\s+regards\b", re.I),
    (r"\bSincerely\b", re.I),
    (r"\bOn\s.{3,60}\swrote:", re.I),
]


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def reject_duplicates(pairs):
    keys = [key for key, _ in pairs]
    duplicated = sorted({key for key in keys if keys.count(key) > 1})
    if duplicated:
        raise ValueError(f"duplicate key(s) {duplicated}")
    return dict(pairs)


def canonical(manifest):
    """The one accepted serialisation: fixed key order, two spaces, final newline."""
    ordered = {
        "schema_version": manifest["schema_version"],
        "assets": [{field: record[field] for field in FIELDS} for record in manifest["assets"]],
        "excluded": [{"path": e["path"], "reason": e["reason"]} for e in manifest["excluded"]],
    }
    return json.dumps(ordered, indent=2, ensure_ascii=False) + "\n"


def brands(root, problems):
    path = root / BRANDS_FILE
    try:
        block = re.search(r"const BRANDS: &\[&str\] = &\[(.*?)\];", path.read_text(), re.S)
        words = set(re.findall(r'"([^"]+)"', block.group(1)))
    except (OSError, AttributeError):
        problems.append(f"{BRANDS_FILE}: the brand word list was not found")
        return set()
    if not words:
        problems.append(f"{BRANDS_FILE}: the brand word list is empty")
    return words


def safe_file(root, relative):
    """The file at a repository-relative path, or None."""
    if not isinstance(relative, str) or not relative or relative.startswith("/"):
        return None
    if ".." in Path(relative).parts:
        return None
    path = root / relative
    return path if path.is_file() else None


def shipped_files(root, problems):
    """Repository-relative files that the distribution ships."""
    shipped = {}
    script = root / PACKAGE_SCRIPT
    if not script.is_file():
        problems.append(f"{PACKAGE_SCRIPT}: not found, the distribution inventory is unknown")
    else:
        directories = re.findall(r'map pack (\S+) "\$out', script.read_text())
        if not directories:
            problems.append(f"{PACKAGE_SCRIPT}: no `map pack` line found, nothing to compare with")
        for directory in directories:
            base = root / directory
            if not base.is_dir():
                problems.append(f"{PACKAGE_SCRIPT}: packs {directory}, which does not exist")
            for file in sorted(base.rglob("*")) if base.is_dir() else []:
                if file.is_file():
                    shipped[file.relative_to(root).as_posix()] = f"packed from {directory}"
    assets = (root / "assets").resolve()
    for source in sorted(root.glob("crates/*/src/**/*.rs")) + sorted(root.glob("apps/*/src/**/*.rs")):
        for name in re.findall(r'include_(?:str|bytes)!\(\s*"([^"]+)"', source.read_text()):
            target = (source.parent / name).resolve()
            if target.is_relative_to(assets) and target.is_file():
                relative = target.relative_to(root.resolve()).as_posix()
                shipped[relative] = f"embedded by {source.relative_to(root).as_posix()}"
    return shipped


def vehicle_art_problems(root):
    """`vehicles*.carsymart` is complete vehicle art for personal local use: it may exist only
    below data/raw/ (git-ignored). Anywhere else in the tree, an export directory such as dist/
    or apps/godot-project included, it could be committed or distributed."""
    problems = []
    raw = (root / "data" / "raw").resolve()
    for current, directories, names in os.walk(root):
        here = Path(current).resolve()
        directories[:] = [d for d in directories if d not in VEHICLE_ART_SKIP
                          and (here / d).resolve() != raw]
        for name in names:
            if fnmatch.fnmatch(name, VEHICLE_ART):
                relative = (Path(current) / name).relative_to(root).as_posix()
                problems.append(
                    f"{relative}: restricted local-only vehicle art ({VEHICLE_ART}) outside data/raw/; "
                    "it must never be committed, bundled, exported or distributed"
                )
    return problems


def city_art_problems(root):
    """City visuals made with local CARLA textures (`*local-carla*`: style, textures, glb) are for
    personal local use: only below data/raw/ (git-ignored), never in the tree or an export."""
    problems = []
    raw = (root / "data" / "raw").resolve()
    for current, directories, names in os.walk(root):
        here = Path(current).resolve()
        directories[:] = [d for d in directories if d not in VEHICLE_ART_SKIP
                          and (here / d).resolve() != raw]
        for name in directories + names:
            if fnmatch.fnmatch(name, CITY_LOCAL_ART):
                relative = (Path(current) / name).relative_to(root).as_posix()
                problems.append(
                    f"{relative}: local-only city art ({CITY_LOCAL_ART}) outside data/raw/; "
                    "it must never be committed, bundled, exported or distributed"
                )
    return problems


def city_package_problems(root):
    """`*.carsymcity` (a packed OSM city, either style) may exist only below data/raw/, like the other
    generated local data: anywhere else it could be committed, bundled or distributed."""
    problems = []
    raw = (root / "data" / "raw").resolve()
    for current, directories, names in os.walk(root):
        here = Path(current).resolve()
        directories[:] = [d for d in directories if d not in VEHICLE_ART_SKIP
                          and (here / d).resolve() != raw]
        for name in names:
            if fnmatch.fnmatch(name, "*.carsymcity"):
                relative = (Path(current) / name).relative_to(root).as_posix()
                problems.append(f"{relative}: a built city (*.carsymcity) outside data/raw/; "
                                "it must never be committed, bundled, exported or distributed")
    return problems


def export_problems(root):
    """What could let local art (data/raw, the art package) into a distribution.

    The export is a copy of apps/godot-project (ci/package-linux.sh), so the art
    package, which is read from outside the project at run time, can only get in
    through a link or a copy placed there, or through a script that names data/raw.
    """
    problems = []
    ignore = root / ".gitignore"
    lines = ignore.read_text().splitlines() if ignore.is_file() else []
    if "/data/raw/" not in (line.strip() for line in lines):
        problems.append(".gitignore: `/data/raw/` is not ignored (local art and extracts live there)")
    presets = root / EXPORT_PRESETS
    text = presets.read_text() if presets.is_file() else ""
    filters = re.findall(r'^exclude_filter="([^"]*)"', text, re.M)
    if not filters or not all("*.carsymart" in f for f in filters):
        problems.append(f"{EXPORT_PRESETS}: every exclude_filter must exclude *.carsymart")
    if not filters or not all("*.carsymcity" in f and "city-*.glb" in f for f in filters):
        problems.append(f"{EXPORT_PRESETS}: every exclude_filter must exclude *.carsymcity and city-*.glb (built OSM cities)")
    project = root / GODOT_PROJECT
    for current, directories, names in os.walk(project):
        directories[:] = [d for d in directories if d not in (".godot", "bin")]
        for name in directories + names:
            file = Path(current) / name
            relative = file.relative_to(root).as_posix()
            if file.is_symlink():
                problems.append(f"{relative}: a link inside {GODOT_PROJECT} would be exported")
            elif name.endswith(".carsymart"):
                problems.append(f"{relative}: an art package inside {GODOT_PROJECT} would be exported")
            elif any(fnmatch.fnmatch(name, pattern) for pattern in CITY_FILES):
                problems.append(f"{relative}: a built city inside {GODOT_PROJECT} would be exported")
    script = root / PACKAGE_SCRIPT
    code = [line for line in script.read_text().splitlines() if not line.lstrip().startswith("#")] \
        if script.is_file() else []
    for line in code:
        if "data/raw" in line or "carsymart" in line:
            problems.append(f"{PACKAGE_SCRIPT}: `{line.strip()}` names local art or raw data")
    for line in code:
        if "vehicles" in line and "carsymart" in line:
            problems.append(f"{PACKAGE_SCRIPT}: `{line.strip()}` names the local-only vehicle package")
    for line in text.splitlines():
        if re.match(r"\s*(include_filter|export_files|export_path)\s*=", line) and "vehicles" in line \
                and "carsymart" in line:
            problems.append(f"{EXPORT_PRESETS}: `{line.strip()}` includes the local-only vehicle package")
    for line in code:
        if "carsymcity" in line or "data/raw/city" in line or ("city" in line and ".glb" in line):
            problems.append(f"{PACKAGE_SCRIPT}: `{line.strip()}` names a built city")
    for line in text.splitlines():
        if re.match(r"\s*(include_filter|export_files|export_path)\s*=", line) and (
                "carsymcity" in line or ("city" in line and ".glb" in line)):
            problems.append(f"{EXPORT_PRESETS}: `{line.strip()}` includes a built city")
    for line in code:
        if "local-carla" in line:
            problems.append(f"{PACKAGE_SCRIPT}: `{line.strip()}` names the local-only city visuals")
    problems.extend(vehicle_art_problems(root))
    problems.extend(city_art_problems(root))
    problems.extend(city_package_problems(root))
    forbidden = [line for line in code if line.startswith("forbidden=")]
    if not any("carla" in line and "town" in line for line in forbidden):
        problems.append(f"{PACKAGE_SCRIPT}: the `forbidden=` file-name filter must keep `carla` and `town`")
    return problems


def check_record(root, index, record, problems):
    where = f"assets[{index}]"
    if not isinstance(record, dict):
        problems.append(f"{where}: not an object")
        return
    name = record.get("asset_id") if isinstance(record.get("asset_id"), str) else where
    where = f"{where} ({name})"
    unknown = sorted(set(record) - set(FIELDS))
    missing = [field for field in FIELDS if field not in record]
    if unknown:
        problems.append(f"{where}: unknown field(s) {unknown}")
    if missing:
        problems.append(f"{where}: missing field(s) {missing}")
        return

    def text(field):
        value = record[field]
        if not isinstance(value, str) or not value.strip() or value != value.strip():
            problems.append(f"{where}: `{field}` must be a non-empty, trimmed string")
            return False
        return True

    for field in ("asset_id", "kind", "source", "derived_file", "licence", "attribution",
                  "third_party_content", "redistribution", "evidence", "status"):
        text(field)
    if isinstance(record["asset_id"], str) and not ASSET_ID.fullmatch(record["asset_id"]):
        problems.append(f"{where}: `asset_id` must match {ASSET_ID.pattern}")
    for field, allowed in (("kind", KINDS), ("third_party_content", THIRD_PARTY),
                           ("redistribution", REDISTRIBUTION), ("status", STATUSES)):
        if record[field] not in allowed:
            problems.append(f"{where}: `{field}` = {record[field]!r} is not one of {sorted(allowed)}")
    if record["source_sha256"] is not None and not (
        isinstance(record["source_sha256"], str) and SHA256.fullmatch(record["source_sha256"])
    ):
        problems.append(f"{where}: `source_sha256` must be 64 lowercase hex digits or null")
    if not (isinstance(record["derived_sha256"], str) and SHA256.fullmatch(record["derived_sha256"])):
        problems.append(f"{where}: `derived_sha256` must be 64 lowercase hex digits")
    if not (isinstance(record["licence"], str) and SPDX.fullmatch(record["licence"])):
        problems.append(f"{where}: `licence` is not an SPDX-style expression")
    if not isinstance(record["ships_in_distribution"], bool):
        problems.append(f"{where}: `ships_in_distribution` must be true or false")

    file = safe_file(root, record["derived_file"])
    if file is None:
        problems.append(f"{where}: `derived_file` {record['derived_file']!r} is not a file of the repository")
    elif isinstance(record["derived_sha256"], str) and sha256(file) != record["derived_sha256"]:
        problems.append(
            f"{where}: SHA-256 of {record['derived_file']} is {sha256(file)}, "
            f"the manifest says {record['derived_sha256']}"
        )

    if record["ships_in_distribution"] is True:
        if record["redistribution"] in BLOCKING:
            problems.append(
                f"{where}: ships in the distribution but redistribution is {record['redistribution']}"
            )
        if record["third_party_content"] == "unknown":
            problems.append(f"{where}: ships in the distribution but its third-party content is unknown")
    if record["third_party_content"] == "yes_trademarks" and (
        record["redistribution"] != "restricted" or record["ships_in_distribution"] is not False
    ):
        problems.append(f"{where}: `yes_trademarks` content must be `restricted` and not shipped")
    if record["redistribution"] == "pending_verification" and record["status"] != "open":
        problems.append(f"{where}: pending_verification needs status `open`")
    if record["redistribution"] == "cleared" and record["status"] != "documented":
        problems.append(f"{where}: `cleared` needs status `documented`")
    if record["redistribution"] == "cleared" and record["third_party_content"] == "unknown":
        problems.append(f"{where}: `cleared` with unknown third-party content")


def check(root):
    """Every problem found in the manifest of the repository at `root`."""
    root = Path(root)
    problems = []
    path = root / MANIFEST
    try:
        raw = path.read_text()
        manifest = json.loads(raw, object_pairs_hook=reject_duplicates)
    except (OSError, ValueError) as error:
        return [f"{MANIFEST}: {error}"]

    for pattern, flags in LETTER:
        if re.search(pattern, raw, flags):
            problems.append(f"{MANIFEST}: text that looks like a quoted letter ({pattern!r})")
    if not isinstance(manifest, dict) or set(manifest) != {"schema_version", "assets", "excluded"}:
        return problems + [f"{MANIFEST}: the keys must be exactly schema_version, assets, excluded"]
    if manifest["schema_version"] != SCHEMA_VERSION:
        problems.append(f"schema_version must be {SCHEMA_VERSION}")
    if not isinstance(manifest["assets"], list) or not isinstance(manifest["excluded"], list):
        return problems + ["`assets` and `excluded` must be lists"]

    records = manifest["assets"]
    for index, record in enumerate(records):
        check_record(root, index, record, problems)
    excluded = {}
    for index, entry in enumerate(manifest["excluded"]):
        if not (isinstance(entry, dict) and set(entry) == {"path", "reason"}
                and all(isinstance(entry[key], str) and entry[key].strip() for key in entry)):
            problems.append(f"excluded[{index}]: must be {{path, reason}} with non-empty strings")
            continue
        if safe_file(root, entry["path"]) is None:
            problems.append(f"excluded[{index}]: {entry['path']!r} is not a file of the repository")
        excluded[entry["path"]] = entry["reason"]
    if problems and any("unknown field" in p or "missing field" in p for p in problems):
        return problems

    ids = [r["asset_id"] for r in records]
    files = [r["derived_file"] for r in records]
    for label, values in (("asset_id", ids), ("derived_file", files)):
        for value in sorted({v for v in values if values.count(v) > 1}):
            problems.append(f"duplicate {label} {value!r}")
    if ids != sorted(ids):
        problems.append("`assets` must be sorted by asset_id")
    if list(excluded) != sorted(excluded):
        problems.append("`excluded` must be sorted by path")
    for path_ in sorted(set(files) & set(excluded)):
        problems.append(f"{path_} is both a record and excluded")
    if not problems and raw != canonical(manifest):
        problems.append(f"{MANIFEST} is not in canonical form (ci/check-assets-manifest.sh --update-hashes)")

    # Everything under assets/ has a record or a reason to be left out.
    listed = set(files) | set(excluded)
    for file in sorted((root / "assets").rglob("*")):
        relative = file.relative_to(root).as_posix()
        if file.is_file() and relative != MANIFEST and relative not in listed:
            problems.append(f"{relative}: no record in the manifest and not excluded")

    # What the distribution ships against what the records say.
    shipped = shipped_files(root, problems)
    by_file = {r["derived_file"]: r for r in records}
    for relative, why in sorted(shipped.items()):
        record = by_file.get(relative)
        if record is None:
            problems.append(f"{relative}: shipped ({why}) but has no record")
        elif record["ships_in_distribution"] is not True:
            problems.append(f"{relative}: shipped ({why}) but its record says ships_in_distribution=false")
    for relative, record in sorted(by_file.items()):
        if record["ships_in_distribution"] is True and relative not in shipped:
            problems.append(f"{relative}: the record says it ships but the distribution does not ship it")
    for relative in sorted(set(shipped) & set(excluded)):
        problems.append(f"{relative}: shipped but excluded from the manifest")

    problems.extend(export_problems(root))

    # Brand names in what a person reads.
    words = brands(root, problems)
    texts = [(r["asset_id"], field, r[field]) for r in records for field in USER_FACING]
    texts += [(path_, "reason", reason) for path_, reason in excluded.items()]
    for owner, field, value in texts:
        for word in re.split(r"[^a-z0-9]+", str(value).lower()):
            if word in words:
                problems.append(f"{owner}: `{field}` names a maker or model ({word!r})")
    return problems


def update_hashes(root):
    root = Path(root)
    manifest = json.loads((root / MANIFEST).read_text(), object_pairs_hook=reject_duplicates)
    for record in manifest["assets"]:
        file = safe_file(root, record["derived_file"])
        if file is None:
            sys.exit(f"{record['asset_id']}: {record['derived_file']} is not a file of the repository")
        record["derived_sha256"] = sha256(file)
    (root / MANIFEST).write_text(canonical(manifest))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--update-hashes", action="store_true",
                        help="rewrite derived_sha256 and the canonical layout, nothing else")
    arguments = parser.parse_args()
    if arguments.update_hashes:
        update_hashes(arguments.root)
    problems = check(arguments.root)
    for problem in problems:
        print(f"FAIL: {problem}", file=sys.stderr)
    if problems:
        sys.exit(1)
    count = len(json.loads((arguments.root / MANIFEST).read_text())["assets"])
    print(f"assets manifest: {count} records, no shipped asset is restricted or pending")


if __name__ == "__main__":
    main()
