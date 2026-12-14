#!/usr/bin/env python3
"""Prints VIEW_* settings for render/shot.gd: two street-level cameras taken from the xodr lines.

    views.py lines.json     (lines.json from xodr_lines.py)

streetA looks along the long road nearest the origin, streetB along the nearest road
that crosses it at a right angle. Deterministic.
"""

import json
import math
import sys


def length(line):
    return sum(math.dist(a, b) for a, b in zip(line, line[1:]))


def main():
    roads = [c for c in json.load(open(sys.argv[1]))["centres"] if length(c) > 90.0]
    roads.sort(key=lambda c: math.hypot(*c[len(c) // 2]))
    first = roads[0]

    def direction(line):
        dx, dy = line[-1][0] - line[0][0], line[-1][1] - line[0][1]
        n = math.hypot(dx, dy)
        return dx / n, dy / n

    ux, uy = direction(first)
    second = next(c for c in roads if abs(direction(c)[0] * ux + direction(c)[1] * uy) < 0.2)
    for name, line in (("streetA", first), ("streetB", second)):
        dx, dy = direction(line)
        x0, y0 = line[len(line) // 4]
        print(f"VIEW_{name}={x0:.1f},{y0:.1f},1.8,{x0 + dx * 110:.1f},{y0 + dy * 110:.1f},8,72")


if __name__ == "__main__":
    main()
