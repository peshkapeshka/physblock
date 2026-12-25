#!/usr/bin/env python3
"""Блоки лебёдки и крепления верёвки (`simulated:rope_winch`, `simulated:rope_connector`).

Формы — по моделям Simulated из его jar (их файлы в мод не копируются): коробки элементов,
повёрнутые как в файле состояний jar, обрезанные клеткой блока. Запуск из папки проекта:
python3 tools/gen_rope_blocks.py <путь к jar simulated>.
"""
import json
import math
import sys
import zipfile

jar = zipfile.ZipFile(sys.argv[1])


def load(path):
    return json.loads(jar.read(path))


def turn(p, x, y):
    """Поворот точки (0..16) вокруг центра: сначала x, потом y (как у блокстейта)."""
    px, py, pz = (c - 8 for c in p)
    for axis, deg in (("x", x), ("y", y)):
        a = math.radians(deg)
        c, s = round(math.cos(a)), round(math.sin(a))
        if axis == "x":
            # x=90 переводит север вниз (как у раздатчика).
            py, pz = py * c + pz * s, -py * s + pz * c
        else:
            # Поворот блокстейта по y — по часовой, если смотреть сверху.
            px, pz = px * c - pz * s, px * s + pz * c
    return [px + 8, py + 8, pz + 8]


def boxes(model, x, y):
    out = []
    for e in model["elements"]:
        corners = [turn([e["from"][0] if i & 1 == 0 else e["to"][0], e["from"][1] if i & 2 == 0 else e["to"][1], e["from"][2] if i & 4 == 0 else e["to"][2]], x, y) for i in range(8)]
        lo = [max(0.0, min(c[k] for c in corners)) for k in range(3)]
        hi = [min(16.0, max(c[k] for c in corners)) for k in range(3)]
        if all(hi[k] > lo[k] for k in range(3)):
            out.append(lo + hi)
    lo = [min(b[k] for b in out) for k in range(3)]
    hi = [max(b[k + 3] for b in out) for k in range(3)]
    return [[round(v / 16, 4) for v in lo + hi]]


def block(name, sounds, hardness):
    states = load(f"assets/simulated/blockstates/{name}.json")["variants"]
    values = {}
    for key, v in states.items():
        props = dict(kv.split("=") for kv in key.split(","))
        model = load("assets/simulated/models/" + v["model"].split(":")[1] + ".json")
        # Порядок свойств формы — как в объявлении ниже.
        values[f"{props['axis_along_first']},{props['facing']}"] = boxes(model, v.get("x", 0), v.get("y", 0))
    return {
        "template": "minecraft:stone",
        "properties": {"hardness": hardness, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": sounds},
        "state_properties": {
            "axis_along_first": {"type": "boolean"},
            "facing": {"type": "enum", "values": ["up", "down", "north", "south", "west", "east"]},
        },
        "default_state": {"axis_along_first": "false", "facing": "up"},
        "shapes": {"properties": ["axis_along_first", "facing"], "values": values},
    }


for name, sounds in (("rope_winch", "minecraft:netherite_block"), ("rope_connector", "minecraft:netherite_block")):
    with open(f"data/simulated/horizon/block/{name}.json", "w") as fh:
        json.dump(block(name, sounds, 2.0), fh, indent=1)
    print(name)
