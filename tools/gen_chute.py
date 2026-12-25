#!/usr/bin/env python3
"""Описание блока create:chute: свойства и формы (Create, MIT: ChuteShapes, AllShapes.CHUTE)."""
import json, pathlib, sys

OUT = pathlib.Path(__file__).resolve().parent.parent / "data/create/horizon/block/chute.json"
STRAIGHT = [(1, 8, 1, 15, 16, 15), (2, 0, 2, 14, 8, 14)]
FULL = (0, 0, 0, 16, 16, 16)
TURN = {
    "south": lambda x0, z0, x1, z1: (x0, z0, x1, z1),
    "north": lambda x0, z0, x1, z1: (16 - x1, 16 - z1, 16 - x0, 16 - z0),
    "east": lambda x0, z0, x1, z1: (z0, x0, z1, x1),
    "west": lambda x0, z0, x1, z1: (16 - z1, x0, 16 - z0, x1),
}


def clip(boxes, lo, hi):
    cut = [(a, max(b, lo), c, d, min(e, hi), f) for a, b, c, d, e, f in boxes]
    return [b for b in cut if b[4] > b[1]]


def shape(facing, kind):
    solid = kind in ("intersection", "encased")
    if facing == "down":
        return [FULL] if solid else STRAIGHT
    slope = []
    for i in range(16):
        x0, z0, x1, z1 = TURN[facing](1, i, 15, i + 1)
        slope.append((x0, i - 15, z0, x1, i + 4, z1))
    return clip([FULL] + slope, -16, 16) if solid else slope


def table(cut):
    values = {}
    for f in ("down", "north", "south", "west", "east"):
        for k in ("normal", "window", "intersection", "encased"):
            values[f"{f},{k}"] = [[v / 16 for v in b] for b in cut(shape(f, k))]
    return {"properties": ["facing", "shape"], "values": values, "default": [[v / 16 for v in b] for b in STRAIGHT]}


d = json.loads(OUT.read_text())
d["properties"].update(hardness=3.0, explosion_resistance=6.0, requires_tool=True, map_color=21)
d["shapes"] = table(lambda b: b)
d["collision_shapes"] = table(lambda b: clip(b, 0, 24))
text = json.dumps(d, separators=(",", ":"))
if "--check" in sys.argv:
    sys.exit(OUT.read_text() != text)
OUT.write_text(text)
