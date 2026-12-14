#!/usr/bin/env python3
"""Writes the road edges and reference lines of a .xodr as JSON polylines (project frame, metres).

    xodr_lines.py map.xodr lines.json

Used by the render harness to draw the road network over the city for the alignment images.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from align_check import road_edges  # noqa: E402


def main():
    roads = road_edges(sys.argv[1], step=1.0)
    out = {"edges": [], "centres": []}
    for left, right, centre in roads:
        out["edges"] += [[[round(float(x), 3), round(float(y), 3)] for x, y in line] for line in (left, right)]
        out["centres"].append([[round(float(x), 3), round(float(y), 3)] for x, y in centre])
    Path(sys.argv[2]).write_text(json.dumps(out, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
