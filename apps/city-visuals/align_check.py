#!/usr/bin/env python3
"""Measures how well the converted city lines up with the OpenDRIVE roads.

    align_check.py city-local.glb --osm extract.osm --xodr map.xodr \
        --project-origin 41.39199,2.16597 [--json report.json]

Four independent checks (all in the project frame, metres):

A. converter: vertices of the built walls at ground level against the OSM building
   outlines projected straight with the project projection (should be ~0 mm).
B. systematic offset: the OSM2World road surface (ASPHALT/PAVING meshes) against the
   road surface of the `.xodr`, cross-correlated over shifts (best shift ~ 0).
C. overlap: area of building roofs lying on `.xodr` road surface (should be ~0).
D. setback: distance from building outline points to the nearest `.xodr` road edge.
"""

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np
from lxml import etree
from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))
from frame import Project  # noqa: E402
from glbio import accessor_array, read_glb  # noqa: E402

RES = 0.25  # raster cell, metres


# ---------------------------------------------------------------- OpenDRIVE

def poly(coefficients, s):
    a, b, c, d = coefficients
    return a + b * s + c * s * s + d * s**3


def road_edges(xodr_path, step=0.5):
    """Per road: arrays (left edge, right edge) of shape (n, 2), plus the reference line."""
    roads = []
    tree = etree.parse(str(xodr_path))
    for road in tree.iter("road"):
        length = float(road.get("length"))
        geometries = [(float(g.get("s")), float(g.get("x")), float(g.get("y")), float(g.get("hdg")),
                       float(g.get("length")), g[0]) for g in road.find("planView").iter("geometry")]
        offsets = sorted((float(o.get("s")), [float(o.get(k)) for k in "abcd"]) for o in road.iter("laneOffset"))
        sections = []
        for section in road.iter("laneSection"):
            def widths(side):
                node = section.find(side)
                items = [] if node is None else [[float(w.get(k)) for k in ("sOffset", "a", "b", "c", "d")]
                                                  for lane in node.iter("lane") for w in lane.iter("width")]
                return items
            sections.append((float(section.get("s")), widths("left"), widths("right")))
        sections.sort(key=lambda t: t[0])
        n = max(2, int(math.ceil(length / step)) + 1)
        ss = np.linspace(0.0, length, n)
        pts = np.zeros((n, 2))
        hdg = np.zeros(n)
        for i, s in enumerate(ss):
            g = geometries[0]
            for candidate in geometries:
                if candidate[0] <= s + 1e-9:
                    g = candidate
            gs, x, y, h0, _gl, kind = g
            d = s - gs
            k = float(kind.get("curvature", 0.0)) if kind.tag == "arc" else 0.0
            if abs(k) < 1e-12:
                pts[i] = (x + d * math.cos(h0), y + d * math.sin(h0))
                hdg[i] = h0
            else:
                h = h0 + k * d
                pts[i] = (x + (math.sin(h) - math.sin(h0)) / k, y - (math.cos(h) - math.cos(h0)) / k)
                hdg[i] = h
        left = np.zeros(n)
        right = np.zeros(n)
        for i, s in enumerate(ss):
            off = 0.0
            for o in offsets:
                if o[0] <= s + 1e-9:
                    off = poly(o[1], s - o[0])
            section = sections[0]
            for candidate in sections:
                if candidate[0] <= s + 1e-9:
                    section = candidate
            local = s - section[0]
            wl = sum(poly(w[1:], local - w[0]) for w in section[1] if w[0] <= local + 1e-9)
            wr = sum(poly(w[1:], local - w[0]) for w in section[2] if w[0] <= local + 1e-9)
            left[i], right[i] = off + wl, off - wr
        normal = np.stack([-np.sin(hdg), np.cos(hdg)], axis=1)
        roads.append((pts + normal * left[:, None], pts + normal * right[:, None], pts))
    return roads


# ---------------------------------------------------------------- OSM

def osm_buildings(osm_path, project):
    tree = etree.parse(str(osm_path))
    nodes = {int(n.get("id")): (float(n.get("lat")), float(n.get("lon"))) for n in tree.iter("node")}
    ways = {}
    for w in tree.iter("way"):
        tags = {t.get("k"): t.get("v") for t in w.findall("tag")}
        ways[int(w.get("id"))] = ([int(n.get("ref")) for n in w.findall("nd")], tags)

    def ring(refs):
        lat = np.array([nodes[r][0] for r in refs if r in nodes])
        lon = np.array([nodes[r][1] for r in refs if r in nodes])
        x, y = project.forward(lat, lon)
        return np.stack([x, y], axis=1)

    rings = {}
    for wid, (refs, tags) in ways.items():
        if ("building" in tags or "building:part" in tags) and len(refs) >= 4 and refs[0] == refs[-1]:
            rings[f"w{wid}"] = ring(refs)
    for r in tree.iter("relation"):
        tags = {t.get("k"): t.get("v") for t in r.findall("tag")}
        if tags.get("type") == "multipolygon" and ("building" in tags or "building:part" in tags):
            for m in r.findall("member"):
                if m.get("type") == "way" and m.get("role") == "outer" and int(m.get("ref")) in ways:
                    refs = ways[int(m.get("ref"))][0]
                    if len(refs) >= 4 and refs[0] == refs[-1]:
                        rings[f"r{r.get('id')}"] = ring(refs)
    return rings


def distance_to_segments(points, rings, chunk=2000):
    """Distance and offset vector from each point to the nearest segment of any ring."""
    a = np.concatenate([r[:-1] for r in rings])
    b = np.concatenate([r[1:] for r in rings])
    ab = b - a
    length2 = np.maximum((ab * ab).sum(axis=1), 1e-12)
    best = np.full(len(points), np.inf)
    vec = np.zeros((len(points), 2))
    for start in range(0, len(points), chunk):
        p = points[start:start + chunk]
        t = np.clip(((p[:, None, :] - a[None]) * ab[None]).sum(axis=2) / length2[None], 0.0, 1.0)
        foot = a[None] + t[..., None] * ab[None]
        diff = p[:, None, :] - foot
        d2 = (diff * diff).sum(axis=2)
        j = d2.argmin(axis=1)
        idx = np.arange(len(p))
        best[start:start + chunk] = np.sqrt(d2[idx, j])
        vec[start:start + chunk] = -diff[idx, j]
    return best, vec


def sample_ring(ring, step=1.0):
    out = []
    for p, q in zip(ring[:-1], ring[1:]):
        n = max(1, int(np.hypot(*(q - p)) / step))
        out.extend(p + (q - p) * (i / n) for i in range(n))
    return np.array(out)


# ---------------------------------------------------------------- raster

class Grid:
    def __init__(self, x0, y0, x1, y1, res):
        self.x0, self.y1, self.res = x0, y1, res
        self.w, self.h = int(math.ceil((x1 - x0) / res)), int(math.ceil((y1 - y0) / res))

    def px(self, xy):
        return [((x - self.x0) / self.res, (self.y1 - y) / self.res) for x, y in xy]

    def canvas(self):
        image = Image.new("L", (self.w, self.h), 0)
        return image, ImageDraw.Draw(image)


def raster_roads(roads, grid):
    image, draw = grid.canvas()
    for left, right, _ in roads:
        for i in range(len(left) - 1):
            draw.polygon(grid.px([left[i], left[i + 1], right[i + 1], right[i]]), fill=255)
    return np.asarray(image) > 0


# ---------------------------------------------------------------- glb

def glb_triangles(document, binary, frame_up=True):
    """Per node: osmId, list of (material name, positions(N,3), up-facing mask per triangle)."""
    for node in document["nodes"]:
        if "mesh" not in node:
            continue
        osm = node.get("extras", {}).get("osmId", "")
        for primitive in document["meshes"][node["mesh"]]["primitives"]:
            position = accessor_array(document, binary, primitive["attributes"]["POSITION"]).astype(np.float64)
            if "indices" in primitive:
                position = position[accessor_array(document, binary, primitive["indices"])]
            tri = position.reshape(-1, 3, 3)
            material = document["materials"][primitive["material"]].get("name", "") if "material" in primitive else ""
            yield osm, material, tri


def shift_by_correlation(a, b, search=16):
    """Pixel shift (dx, dy) of b that best matches a, by FFT cross-correlation, with sub-pixel refinement."""
    fa, fb = np.fft.rfft2(a.astype(np.float32) - a.mean()), np.fft.rfft2(b.astype(np.float32) - b.mean())
    corr = np.fft.irfft2(fa * np.conj(fb), s=a.shape)
    corr = np.roll(corr, (search, search), axis=(0, 1))[: 2 * search + 1, : 2 * search + 1] if False else corr
    # search window around zero shift only
    best, best_shift = -1e30, (0, 0)
    for dy in range(-search, search + 1):
        for dx in range(-search, search + 1):
            value = corr[dy % a.shape[0], dx % a.shape[1]]
            if value > best:
                best, best_shift = value, (dx, dy)
    dx, dy = best_shift

    def refine(minus, centre, plus):
        denominator = minus - 2 * centre + plus
        return 0.0 if denominator == 0 else 0.5 * (minus - plus) / denominator

    h, w = a.shape
    sx = refine(corr[dy % h, (dx - 1) % w], corr[dy % h, dx % w], corr[dy % h, (dx + 1) % w])
    sy = refine(corr[(dy - 1) % h, dx % w], corr[dy % h, dx % w], corr[(dy + 1) % h, dx % w])
    return dx + sx, dy + sy


def percentiles(values):
    values = np.asarray(values)
    if not len(values):
        return {}
    return {"n": int(len(values)), "mean": float(values.mean()),
            **{f"p{q}": float(np.percentile(values, q)) for q in (5, 25, 50, 75, 95, 99)},
            "max": float(values.max())}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("glb")
    parser.add_argument("--osm", required=True)
    parser.add_argument("--xodr", required=True)
    parser.add_argument("--project-origin", required=True)
    parser.add_argument("--bbox", default="41.3895,2.1625,41.3945,2.1695",
                        help="S,W,N,E: only buildings whose outline lies inside are counted")
    parser.add_argument("--json")
    arguments = parser.parse_args()
    project = Project(*(float(v) for v in arguments.project_origin.split(",")))
    report = {}

    south, west, north, east = (float(v) for v in arguments.bbox.split(","))
    x0, y0 = (float(v) for v in project.forward(south, west))
    x1, y1 = (float(v) for v in project.forward(north, east))
    rings_all = osm_buildings(arguments.osm, project)
    inside = {k: r for k, r in rings_all.items()
              if r[:, 0].min() > x0 and r[:, 0].max() < x1 and r[:, 1].min() > y0 and r[:, 1].max() < y1}
    report["buildings"] = {"outlines_in_extract": len(rings_all), "outlines_inside_bbox": len(inside)}

    document, binary = read_glb(arguments.glb)
    # the vertex data is Z-up in the project frame (the root node only rotates it for viewers)
    ground, roofs, o2w_road = [], [], []
    # OSM2World exports an `osmId` for roads, trees and furniture but not for buildings,
    # so the nodes without one are the buildings
    for osm, material, tri in glb_triangles(document, binary):
        wall_normal = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        wall = np.abs(wall_normal[:, 2]) < 0.2 * np.maximum(np.linalg.norm(wall_normal, axis=1), 1e-12)
        if not osm:
            pts = tri[wall].reshape(-1, 3)
            low = pts[(pts[:, 2] < 0.1) & (pts[:, 0] > x0 + 2) & (pts[:, 0] < x1 - 2)
                      & (pts[:, 1] > y0 + 2) & (pts[:, 1] < y1 - 2)]
            if len(low):
                ground.append(low[:, :2])
        normal = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        up = normal[:, 2] > 0.5 * np.linalg.norm(normal, axis=1)
        if not osm:
            roofs.append(tri[up & (tri[:, :, 2].min(axis=1) > 2.0)][:, :, :2])
        if material in ("ASPHALT", "PAVING_STONE") or material.startswith("Asphalt"):
            o2w_road.append(tri[up][:, :, :2])

    # A. converter check
    if ground:
        points = np.unique(np.round(np.concatenate(ground), 3), axis=0)
        d, vec = distance_to_segments(points, list(rings_all.values()))
        near = d < 1.0
        report["A_wall_bottom_vs_osm_outline"] = {
            "vertices": int(len(points)), "distance_m": percentiles(d),
            "mean_offset_east_north_m": [float(vec[near, 0].mean()), float(vec[near, 1].mean())] if near.any() else None}

    # roads
    roads = road_edges(arguments.xodr)
    pad = 40.0
    grid = Grid(x0 - pad, y0 - pad, x1 + pad, y1 + pad, RES)
    xodr_mask = raster_roads(roads, grid)
    report["xodr"] = {"roads": len(roads), "road_surface_m2": float(xodr_mask.sum() * RES * RES)}

    # B. systematic offset between the OSM2World roads and the xodr roads
    if o2w_road:
        image, draw = grid.canvas()
        for tri in np.concatenate(o2w_road):
            draw.polygon(grid.px(tri), fill=255)
        o2w_mask = np.asarray(image) > 0
        coarse = 2  # 0.5 m cells for the correlation
        a = xodr_mask[: grid.h // coarse * coarse, : grid.w // coarse * coarse].reshape(grid.h // coarse, coarse, grid.w // coarse, coarse).mean(axis=(1, 3))
        b = o2w_mask[: grid.h // coarse * coarse, : grid.w // coarse * coarse].reshape(grid.h // coarse, coarse, grid.w // coarse, coarse).mean(axis=(1, 3))
        dx, dy = shift_by_correlation(a, b)
        union = (xodr_mask | o2w_mask).sum()
        report["B_o2w_road_vs_xodr_road"] = {
            "o2w_road_surface_m2": float(o2w_mask.sum() * RES * RES),
            "iou_at_zero_shift": float((xodr_mask & o2w_mask).sum() / max(union, 1)),
            "best_shift_of_o2w_east_m": float(dx * RES * coarse), "best_shift_of_o2w_north_m": float(-dy * RES * coarse),
            "note": "shift to apply to the OSM2World roads to best match the xodr; near 0 means no systematic offset"}

    # C. overlap of building roofs with the xodr road surface
    if roofs:
        image, draw = grid.canvas()
        for tri in np.concatenate(roofs):
            draw.polygon(grid.px(tri), fill=255)
        roof_mask = np.asarray(image) > 0
        overlap = roof_mask & xodr_mask
        report["C_building_roofs_on_road_surface"] = {
            "roof_area_m2": float(roof_mask.sum() * RES * RES), "overlap_m2": float(overlap.sum() * RES * RES),
            "overlap_fraction_of_roofs": float(overlap.sum() / max(roof_mask.sum(), 1)),
            "overlap_fraction_of_road": float(overlap.sum() / max(xodr_mask.sum(), 1))}

    # D. setback of OSM outlines from the xodr road edges
    edge_rings = []
    for left, right, _ in roads:
        edge_rings.extend([left, right])
    samples = np.concatenate([sample_ring(r, 2.0) for r in inside.values()])
    d, _ = distance_to_segments(samples, edge_rings)
    px = np.array(grid.px(samples))
    px_i = np.clip(px[:, 0].astype(int), 0, grid.w - 1), np.clip(px[:, 1].astype(int), 0, grid.h - 1)
    on_road = xodr_mask[px_i[1], px_i[0]]
    signed = np.where(on_road, -d, d)
    near = signed[np.abs(signed) < 30.0]
    report["D_outline_to_road_edge"] = {
        "outline_samples": int(len(samples)), "samples_within_30m": int(len(near)),
        "samples_on_road_surface": int(on_road.sum()), "signed_distance_m_within_30m": percentiles(near),
        "note": "negative = outline point lies on the xodr road surface"}

    text = json.dumps(report, indent=2)
    print(text)
    if arguments.json:
        Path(arguments.json).write_text(text + "\n")


if __name__ == "__main__":
    main()
