#!/usr/bin/env python3
"""Downloads the pinned CC0 texture zips (see ci/fetch-city-textures.sh)."""

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path


def main():
    root = Path(sys.argv[1])
    base = os.environ.get("CITY_DIR")
    out = (Path(base) if base else root / "data" / "raw" / "city") / "cc0"
    out.mkdir(parents=True, exist_ok=True)
    catalogue = json.loads((root / "assets/city-visuals/cc0-textures.json").read_text())
    for entry in catalogue["textures"]:
        target = out / (entry["download"].split("file=")[-1])
        if target.is_file() and hashlib.sha256(target.read_bytes()).hexdigest() == entry["sha256"]:
            print("ok:", target.name)
            continue
        partial = target.with_suffix(".part")
        subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
                        "--max-filesize", "60000000", "-A", "carsym-city-visuals/0.1 (offline build tool)",
                        "-o", str(partial), entry["download"]], check=True)
        digest = hashlib.sha256(partial.read_bytes()).hexdigest()
        if digest != entry["sha256"]:
            partial.unlink()
            sys.exit(f"error: {entry['name']}: sha256 {digest}, expected {entry['sha256']}")
        partial.rename(target)
        print("fetched:", target.name)
        time.sleep(1.0)


if __name__ == "__main__":
    main()
