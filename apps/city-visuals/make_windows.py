#!/usr/bin/env python3
"""Draws the facade window texture of the city style: our own work, no third-party pixels.

    make_windows.py --out data/raw/city/styles/cc0/textures

Writes `EixampleWindows/EixampleWindows_{Color,Normal,ORM}.png` (1024 x 1024): a tall balcony door
with a stone surround, green wooden leaves with glass, open shutters at both sides and a black
iron railing over a stone slab, as on the Eixample facades. OSM2World tiles it once per 2.5 m of
facade and floor; the wall around it is transparent (alpha mask) so the facade texture shows.
Deterministic: pure drawing code, no randomness.
"""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

S = 1024


class Layer:
    """Colour (RGBA), height, roughness, metalness, occlusion in one set of images."""

    def __init__(self):
        self.colour = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        self.height = np.zeros((S, S), np.float32)
        self.rough = np.full((S, S), 200, np.uint8)
        self.metal = np.zeros((S, S), np.uint8)
        self.occlusion = np.full((S, S), 255, np.uint8)
        self.draw = ImageDraw.Draw(self.colour)

    def rect(self, box, colour, height=0.0, rough=170, metal=0, occlusion=255):
        x0, y0, x1, y1 = box
        self.draw.rectangle([x0, y0, x1 - 1, y1 - 1], fill=colour)
        self.height[y0:y1, x0:x1] = height
        self.rough[y0:y1, x0:x1] = rough
        self.metal[y0:y1, x0:x1] = metal
        self.occlusion[y0:y1, x0:x1] = occlusion


def build():
    L = Layer()
    stone, wood, iron, shutter = (216, 207, 188, 255), (38, 62, 47, 255), (26, 26, 30, 255), (52, 86, 62, 255)
    # stone surround, lintel and sill
    L.rect((292, 112, 732, 150), stone, 60, 190)
    L.rect((300, 150, 724, 905), stone, 40, 190)
    L.rect((262, 884, 762, 928), stone, 95, 190)
    # opening: recessed wooden casement
    L.rect((334, 166, 690, 884), wood, 14, 150, 0, 120)
    for x0, x1 in ((346, 506), (518, 678)):
        L.rect((x0, 178, x1, 872), wood, 22, 150, 0, 150)
        # glass with a vertical gradient and a diagonal sheen, drawn clipped to the pane
        top, bottom = (84, 112, 134), (30, 42, 54)
        w, h = x1 - x0 - 28, 640 - 196
        pane = Image.new("RGBA", (w, h))
        pen = ImageDraw.Draw(pane)
        for y in range(h):
            t = y / h
            pen.line([(0, y), (w, y)], fill=tuple(int(top[i] * (1 - t) + bottom[i] * t) for i in range(3)) + (255,))
        for k in range(36):
            pen.line([(14 + k * 2, h), (96 + k * 2, 0)], fill=(150, 176, 196, 255))
        L.colour.paste(pane, (x0 + 14, 196))
        L.height[196:640, x0 + 14:x1 - 14] = 4
        L.rough[196:640, x0 + 14:x1 - 14] = 25
        L.occlusion[196:640, x0 + 14:x1 - 14] = 200
        L.rect((x0 + 14, 330, x1 - 14, 338), wood, 26, 150)  # transom bar
        L.rect((x0 + 14, 656, x1 - 14, 860), wood, 30, 150)  # lower solid panel
        L.rect((x0 + 34, 676, x1 - 34, 840), (46, 74, 56, 255), 18, 150)
    # open shutters with slats
    for x0, x1 in ((166, 304), (720, 858)):
        L.rect((x0, 160, x1, 890), shutter, 36, 160, 0, 170)
        for y in range(176, 880, 16):
            L.rect((x0 + 8, y, x1 - 8, y + 9), (64, 102, 74, 255), 46, 150)
    # iron railing over the balcony slab
    L.rect((250, 700, 774, 712), iron, 100, 110, 210)
    for x in range(256, 770, 30):
        L.rect((x, 712, x + 8, 884), iron, 100, 110, 210)
    L.rect((250, 842, 774, 856), iron, 100, 110, 210)
    return L


def tangent_normal(height, strength=0.045):
    dy, dx = np.gradient(height)
    n = np.stack([-dx * strength * 8, dy * strength * 8, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    return Image.fromarray(((n * 0.5 + 0.5) * 255 + 0.5).astype(np.uint8), "RGB")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", required=True)
    arguments = parser.parse_args()
    layer = build()
    directory = Path(arguments.out) / "EixampleWindows"
    directory.mkdir(parents=True, exist_ok=True)
    layer.colour.save(directory / "EixampleWindows_Color.png", optimize=False)
    tangent_normal(layer.height).save(directory / "EixampleWindows_Normal.png")
    orm = np.stack([layer.occlusion, layer.rough, layer.metal], axis=-1)
    Image.fromarray(orm, "RGB").save(directory / "EixampleWindows_ORM.png")


if __name__ == "__main__":
    main()
