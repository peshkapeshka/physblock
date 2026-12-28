"""Models for the window of the Wand of Symmetry: `SymmetryWandScreen` turns what it shows, the game only
draws items the way their `gui` display lies. So each picture gets a model of its own that is Create's model
with that turn in its display. Prints where they go in the window.

    python tools/gen_symmetry.py
"""
import json
import math
import os

ASSETS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "physblock")


def turn(axis, degrees):
    n = math.sqrt(sum(a * a for a in axis))
    x, y, z = (a / n for a in axis)
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return [[c + x * x * (1 - c), x * y * (1 - c) - z * s, x * z * (1 - c) + y * s],
            [y * x * (1 - c) + z * s, c + y * y * (1 - c), y * z * (1 - c) - x * s],
            [z * x * (1 - c) - y * s, z * y * (1 - c) + x * s, c + z * z * (1 - c)]]


def mul(*ms):
    out = ms[0]
    for m in ms[1:]:
        out = [[sum(out[i][k] * m[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return out


def at(m, v):
    return [sum(m[i][k] * v[k] for k in range(3)) for i in range(3)]


def euler(m):
    """The angles of a display's `rotation`: about x, then y, then z of the turned model."""
    y = math.asin(max(-1, min(1, m[0][2])))
    return [round(math.degrees(a), 3) for a in (math.atan2(-m[1][2], m[2][2]), y, math.atan2(-m[0][1], m[0][0]))]


X, Y, Z = (1, 0, 0), (0, 1, 0), (0, 0, 1)
FLIP = [[1, 0, 0], [0, -1, 0], [0, 0, 1]]


def write(path, data):
    path = os.path.join(ASSETS, path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, indent=2)
        f.write("\n")


def model(name, parent, rotation, translation, scale):
    gui = {"rotation": euler(rotation), "translation": [round(t, 3) for t in translation], "scale": [scale] * 3}
    write(f"models/item/symmetry_gui/{name}.json", {"parent": parent, "display": {"gui": gui}})
    return {"type": "minecraft:model", "model": f"physblock:item/symmetry_gui/{name}"}


# The mirror: at (26, 39), 16 wide, turned about its corner by -22.5 degrees around (.3, 1, 0), then flipped.
tilt = turn((.3, 1, 0), -22.5)
middle = at(mul(tilt, FLIP), [.5, .5, .5])
print("MIRROR_AT", [round(v, 2) for v in (26 + 16 * middle[0] - 8, 39 + 16 * middle[1] - 8)])
for name, parent, degrees in [("plane_z", "plane", 0), ("plane_x", "plane", 90), ("cross_y", "crossplane", 0),
                              ("cross_d", "crossplane", 45), ("triple", "tripleplane", 0)]:
    shown = model(name, f"create:block/symmetry_effect/{parent}", mul(FLIP, tilt, FLIP, turn(Y, degrees)), [0, 0, 0], 1)
    write(f"items/symmetry_gui/{name}.json", {"model": shown, "oversized_in_gui": True})

# The wand: `GuiGameElement.of(wand).scale(4).rotate(-70, 20, 20).at(178, 448, -150)`; an item is drawn
# around (8, -8, 100) of the flipped space, and the turns go z, x, y.
lie = mul(turn(Z, 20), turn(X, -70), turn(Y, 20))
middle = at(lie, [8, -8, 100])
print("WAND_AT", [round(v, 2) for v in (178 + 4 * middle[0] - 32, 448 - 4 * middle[1] - 32)])
own = mul(turn(X, 42), turn(Y, 135), turn(Z, 32))
parts = [model(f"wand_{part}", f"create:item/wand_of_symmetry/{part}", mul(lie, own), at(lie, [-1.7, -1.7, 3]), .8)
         for part in ("item", "core", "core_glow", "bits")]
write("items/symmetry_gui/wand.json", {"model": {"type": "minecraft:composite", "models": parts}, "oversized_in_gui": True})
