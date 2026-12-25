#!/usr/bin/env python3
"""Модели бака (`create:fluid_tank`) со связанными текстурами — своя геометрия, текстуры Create.

Create склеивает текстуры баков кодом (`FluidTankModel`, CT); Horizon так не умеет, поэтому на
каждое положение блока в конструкции (ширина, столбец, ряд, верх, низ) — своя модель, где каждая
грань берёт нужную плитку 16×16 из листа 4×4 (`CTType.RECTANGLE`): по горизонтали 0 — один, 1 —
есть сосед справа, 2 — с обеих сторон, 3 — слева; по вертикали 0 — есть снизу, 1 — с обеих, 2 —
сверху, 3 — один. Окна — как у Create: у ширины 1 по центру каждой стороны, у 2 — на стыке двух
блоков стороны, у 3 — в среднем блоке стороны.

Пишет assets/physblock/models/block/tank/*.json и assets/create/blockstates/fluid_tank.json.
Запуск: python3 tools/gen_tank_models.py (из папки проекта).
"""
import json
import os

SIDE = "create:block/fluid_tank_connected"
TOP = "create:block/fluid_tank_top_connected"
INNER = "create:block/fluid_tank_inner_connected"
WINDOW = "create:block/fluid_tank_window"
WINDOW_SINGLE = "create:block/fluid_tank_window_single"

# Стороны: нормаль, ось «вправо» по текстуре (u растёт), как у ванильной модели.
FACES = {
    "north": ((0, 0, -1), (-1, 0, 0)),
    "south": ((0, 0, 1), (1, 0, 0)),
    "east": ((1, 0, 0), (0, 0, -1)),
    "west": ((-1, 0, 0), (0, 0, 1)),
}


def tile(left, right, up, down):
    x = 2 if left and right else 3 if left else 1 if right else 0
    y = 1 if up and down else 2 if up else 0 if down else 3
    return x, y


def uv(t, u0, v0, u1, v1):
    """Участок (в пикселях плитки 0..16) плитки `t` листа 4×4 — в координатах модели 0..16."""
    return [t[0] * 4 + u0 / 4, t[1] * 4 + v0 / 4, t[0] * 4 + u1 / 4, t[1] * 4 + v1 / 4]


def model(w, col, row, top, bottom, windows=True):
    inside = lambda dx, dz: 0 <= col + dx < w and 0 <= row + dz < w
    elements = []
    y_lo = 4 if bottom else 0
    y_hi = 12 if top else 16
    for name, (n, r) in FACES.items():
        if inside(n[0], n[2]):
            continue
        # Соседи по текстуре: слева — против `r`, справа — по `r`.
        left = inside(-r[0], -r[2])
        right = inside(r[0], r[2])
        t_out = tile(left, right, not top, not bottom)
        t_in = tile(right, left, not top, not bottom)
        # Положение блока вдоль стороны (0 — левый край по текстуре).
        along = (col if r[0] else row) if (r[0] > 0 or r[2] > 0) else (w - 1 - (col if r[0] else row))
        # Окно: отрезок по u (в пикселях блока по текстуре).
        hole = None
        if w == 1:
            hole = (4, 12)
        elif w == 2:
            hole = (12, 16) if along == 0 else (0, 4)
        elif along == 1:
            hole = (4, 12)
        if not windows:
            hole = None
        pieces = []  # (u0, u1, y0, y1) — стенка без окна
        if hole is None:
            pieces.append((0, 16, 0, 16))
        else:
            a, b = hole
            if a > 0:
                pieces.append((0, a, 0, 16))
            if b < 16:
                pieces.append((b, 16, 0, 16))
            if y_lo > 0:
                pieces.append((a, b, 0, y_lo))
            if y_hi < 16:
                pieces.append((a, b, y_hi, 16))
        for u0, u1, y0, y1 in pieces:
            elements.append(wall(name, n, r, u0, u1, y0, y1, t_out, t_in))
        if hole is not None:
            elements.append(pane(name, n, r, hole, y_lo, y_hi, top, bottom))
    # Крышка и дно: 4 пикселя, снаружи — лист верха, внутри — лист изнанки.
    lr = lambda: (inside(-1, 0), inside(1, 0), inside(0, -1), inside(0, 1))
    l, rr, nn, ss = lr()
    if top:
        elements.append({
            "from": [0, 12, 0], "to": [16, 16, 16],
            "faces": {
                "up": {"uv": uv(tile(l, rr, nn, ss), 0, 0, 16, 16), "texture": "#top"},
                "down": {"uv": uv(tile(l, rr, ss, nn), 0, 0, 16, 16), "texture": "#inner"},
            },
        })
    if bottom:
        elements.append({
            "from": [0, 0, 0], "to": [16, 4, 16],
            "faces": {
                "down": {"uv": uv(tile(l, rr, ss, nn), 0, 0, 16, 16), "texture": "#top"},
                "up": {"uv": uv(tile(l, rr, nn, ss), 0, 0, 16, 16), "texture": "#inner"},
            },
        })
    single = top and bottom
    return {
        "parent": "block/block",
        "ambientocclusion": False,
        "textures": {"particle": "create:block/fluid_tank", "side": SIDE, "top": TOP, "inner": INNER, "window": WINDOW_SINGLE if single else WINDOW},
        "elements": elements,
    }


def box(n, r, u0, u1, y0, y1, depth0, depth1):
    """Коробка у стороны с нормалью `n`: отрезок u (по `r`) и глубина от наружной грани внутрь."""
    pts = []
    for u in (u0, u1):
        for d in (depth0, depth1):
            # Точка: центр + u по r (u=0 — левый край по текстуре) + глубина против нормали.
            x = 8 + (u - 8) * r[0] + (8 - d) * n[0]
            z = 8 + (u - 8) * r[2] + (8 - d) * n[2]
            pts.append((x, z))
    xs = [p[0] for p in pts]
    zs = [p[1] for p in pts]
    return [min(xs), y0, min(zs)], [max(xs), y1, max(zs)]


OPPOSITE = {"north": "south", "south": "north", "east": "west", "west": "east"}


def wall(name, n, r, u0, u1, y0, y1, t_out, t_in):
    f, t = box(n, r, u0, u1, y0, y1, 0, 1)
    return {
        "from": f, "to": t,
        "faces": {
            name: {"uv": uv(t_out, u0, 16 - y1, u1, 16 - y0), "texture": "#side"},
            # Изнутри стенка видна зеркально: u идёт в другую сторону.
            OPPOSITE[name]: {"uv": uv(t_in, 16 - u1, 16 - y1, 16 - u0, 16 - y0), "texture": "#inner"},
        },
    }


def pane(name, n, r, hole, y_lo, y_hi, top, bottom):
    a, b = hole
    f, t = box(n, r, a, b, y_lo, y_hi, 1.05, 1.05)
    width = b - a
    if top and bottom:
        u = (4, 12) if width == 8 else ((8, 12) if a == 12 else (4, 8))
        u = (u[0] - 4, u[1] - 4)
        v = (0, 8)
    elif top:
        u = (0, 8) if width == 8 else ((4, 8) if a == 12 else (0, 4))
        v = (0, 12)
    elif bottom:
        u = (0, 8) if width == 8 else ((4, 8) if a == 12 else (0, 4))
        v = (4, 16)
    else:
        u = (8, 16) if width == 8 else ((12, 16) if a == 12 else (8, 12))
        v = (0, 16)
    face = {"uv": [u[0], v[0], u[1], v[1]], "texture": "#window"}
    back = {"uv": [u[1], v[0], u[0], v[1]], "texture": "#window"}
    return {"from": f, "to": t, "faces": {name: face, OPPOSITE[name]: back}}


def main():
    out = "assets/physblock/models/block/tank"
    os.makedirs(out, exist_ok=True)
    variants = {}
    for w in (1, 2, 3):
        for col in range(w):
            for row in range(w):
                for top in (False, True):
                    for bottom in (False, True):
                        name = f"w{w}_c{col}_r{row}_{'t' if top else ''}{'b' if bottom else ''}".rstrip("_")
                        with open(f"{out}/{name}.json", "w") as fh:
                            json.dump(model(w, col, row, top, bottom), fh, indent=1)
                        key = f"bottom={str(bottom).lower()},col={col},row={row},top={str(top).lower()},width={w}"
                        plain = model(w, col, row, top, bottom, windows=False)
                        closed = name
                        if plain != model(w, col, row, top, bottom):
                            closed += "_plain"
                            with open(f"{out}/{closed}.json", "w") as fh:
                                json.dump(plain, fh, indent=1)
                        for shape in ("plain", "window", "window_nw", "window_sw", "window_ne", "window_se"):
                            variant = closed if shape == "plain" else name
                            variants[f"{key},shape={shape}"] = {"model": f"physblock:block/tank/{variant}"}
    # Невозможные сочетания (столбец за шириной) — как одиночный бак.
    for w in (1, 2, 3):
        for col in range(3):
            for row in range(3):
                if col < w and row < w:
                    continue
                for top in (False, True):
                    for bottom in (False, True):
                        key = f"bottom={str(bottom).lower()},col={col},row={row},top={str(top).lower()},width={w}"
                        variants[key] = {"model": "physblock:block/tank/w1_c0_r0_tb"}
    os.makedirs("assets/create/blockstates", exist_ok=True)
    with open("assets/create/blockstates/fluid_tank.json", "w") as fh:
        json.dump({"variants": variants}, fh, indent=1)
    print(len(variants), "variants")


if __name__ == "__main__":
    main()
