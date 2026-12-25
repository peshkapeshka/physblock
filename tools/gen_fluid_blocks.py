#!/usr/bin/env python3
"""Описания жидкостных блоков Create (умная труба, вентиль, ручки вентиля, творческий бак,
переносной жидкостный интерфейс, шланговый шкив): data/create/horizon/block, лут, предметы,
теги добычи. Формы — из `AllShapes` Create (MIT). Запуск из корня проекта."""
import json, os

COLORS = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray",
          "cyan", "purple", "blue", "brown", "green", "red", "black"]
# MapColor id красителей (`DyeColor.getMapColor`).
DYE_MAP = {"white": 8, "orange": 15, "magenta": 16, "light_blue": 17, "yellow": 18, "lime": 19, "pink": 20,
           "gray": 21, "light_gray": 22, "cyan": 23, "purple": 24, "blue": 25, "brown": 26, "green": 27,
           "red": 28, "black": 29}
COPPER = {"hardness": 1.0, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False,
          "sounds": "minecraft:copper_block"}
FACINGS = ["up", "down", "north", "south", "west", "east"]
HORIZ = ["north", "south", "west", "east"]

def b(*v):
    return [round(x / 16, 6) for x in v]

def norm(bx):
    x0, y0, z0, x1, y1, z1 = bx
    return [min(x0, x1), min(y0, y1), min(z0, z1), max(x0, x1), max(y0, y1), max(z0, z1)]

def rot_y(bx, facing):
    """`VoxelShaper.forHorizontal(SOUTH)`: модель смотрит на юг, поворот как у blockstate y."""
    x0, y0, z0, x1, y1, z1 = bx
    c = lambda v: v - 0.5
    pts = [(c(x0), c(z0)), (c(x1), c(z1))]
    turn = {"south": 0, "west": 1, "north": 2, "east": 3}[facing]
    for _ in range(turn):  # юг → запад: (x, z) → (-z, x)
        pts = [(-z, x) for x, z in pts]
    (ax, az), (bx_, bz) = pts
    return norm([round(ax + .5, 6), y0, round(az + .5, 6), round(bx_ + .5, 6), y1, round(bz + .5, 6)])

def directional(bx, facing):
    """`forDirectional` из вида «вверх» для симметричных поперёк фигур."""
    x0, y0, z0, x1, y1, z1 = bx
    if facing == "up":
        return bx
    if facing == "down":
        return [x0, 1 - y1, z0, x1, 1 - y0, z1]
    # Ось высоты — по facing, поперечные размеры (симметричны) — на другие оси.
    lo, hi = (y0, y1) if facing in ("south", "east") else (1 - y1, 1 - y0)
    if facing in ("north", "south"):
        return [x0, z0, lo, x1, z1, hi]
    return [lo, z0, x0, hi, z1, x1]

def axis_box(bx, axis):
    """`forAxis` из вида по Y."""
    x0, y0, z0, x1, y1, z1 = bx
    if axis == "y":
        return bx
    if axis == "x":
        return [y0, x0, z0, y1, x1, z1]
    return [x0, z0, y0, x1, z1, y1]

def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as fh:
        json.dump(data, fh, indent=2, ensure_ascii=False)
        fh.write("\n")

def loot(id_, drop=None):
    write(f"data/create/loot_table/blocks/{id_}.json", {
        "type": "minecraft:block",
        "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": f"create:{drop or id_}"}],
                   "conditions": [{"condition": "minecraft:survives_explosion"}]}]})

def item(id_):
    write(f"assets/create/items/{id_}.json", {"model": {"type": "minecraft:model", "model": f"create:item/{id_}"}})

def main():
    blocks = {}
    # Умная жидкостная труба (`SmartFluidPipeBlock`, AllShapes.SMART_FLUID_PIPE_*).
    smart = {
        "floor": [b(4, 4, 0, 12, 12, 16), b(3, 3, 3, 13, 13, 13), b(5, 13, 3, 11, 14, 11), b(5, 14, 4, 11, 15, 10), b(5, 15, 5, 11, 16, 9), b(5, 16, 6, 11, 17, 8)],
        "wall": [b(4, 0, 4, 12, 16, 12), b(3, 3, 3, 13, 13, 13), b(5, 5, 13, 11, 13, 14), b(5, 6, 14, 11, 12, 15), b(5, 7, 15, 11, 11, 16), b(5, 8, 16, 11, 10, 17)],
        "ceiling": [b(4, 4, 0, 12, 12, 16), b(3, 3, 3, 13, 13, 13), b(5, 2, 3, 11, 3, 11), b(5, 1, 4, 11, 2, 10), b(5, 0, 5, 11, 1, 9), b(5, -1, 6, 11, 0, 8)],
    }
    blocks["smart_fluid_pipe"] = {
        "template": "minecraft:heavy_core",
        "properties": dict(COPPER, map_color=40),
        "state_properties": {"face": {"type": "enum", "values": ["floor", "wall", "ceiling"]}, "facing": {"type": "enum", "values": HORIZ}},
        "default_state": {"face": "floor", "facing": "north", "waterlogged": "false"},
        "components": {"minecraft:rarity": "common"},
        "shapes": {"properties": ["face", "facing"], "values": {f"{fa},{f}": [rot_y(x, f) for x in smart[fa]] for fa in smart for f in HORIZ}},
    }
    # Жидкостный вентиль (`FluidValveBlock`, AllShapes.FLUID_VALVE по оси трубы).
    def pipe_axis(facing, along):
        fa = {"up": "y", "down": "y", "north": "z", "south": "z", "west": "x", "east": "x"}[facing]
        others = [a for a in "xyz" if a != fa]
        return others[1] if along else others[0]
    valve = [b(3, 0, 3, 13, 16, 13), b(2, 2, 2, 14, 14, 14)]
    blocks["fluid_valve"] = {
        "template": "minecraft:heavy_core",
        "properties": dict(COPPER),
        "state_properties": {"facing": {"type": "enum", "values": FACINGS}, "axis_along_first": {"type": "boolean"}, "enabled": {"type": "boolean"}},
        "default_state": {"facing": "up", "axis_along_first": "false", "enabled": "false", "waterlogged": "false"},
        "components": {"minecraft:rarity": "common"},
        "shapes": {"properties": ["facing", "axis_along_first"], "values": {
            f"{f},{str(a).lower()}": [axis_box(x, pipe_axis(f, a)) for x in valve] for f in FACINGS for a in (False, True)}},
    }
    # Ручки вентиля (`ValveHandleBlock`, AllShapes.VALVE_HANDLE).
    handle = [b(5, 0, 5, 11, 4, 11), b(1, 3, 1, 15, 8, 15)]
    for c in ["copper"] + COLORS:
        props = dict(COPPER, render_shape="ENTITYBLOCK_ANIMATED")
        if c != "copper":
            props["map_color"] = DYE_MAP[c]
        blocks[f"{c}_valve_handle"] = {
            "template": "minecraft:heavy_core",
            "properties": props,
            "state_properties": {"facing": {"type": "enum", "values": FACINGS}},
            "default_state": {"facing": "up", "waterlogged": "false"},
            "components": {"minecraft:rarity": "common"},
            "shapes": {"properties": ["facing"], "values": {f: [directional(x, f) for x in handle] for f in FACINGS}},
        }
    # Творческий жидкостный бак (`FluidTankBlock.creative`): свойства как у бака, фиолетовый.
    tank = json.load(open("data/create/horizon/block/fluid_tank.json"))
    tank["properties"]["map_color"] = 24
    tank["components"] = {"minecraft:rarity": "epic"}
    blocks["creative_fluid_tank"] = tank
    # Переносной жидкостный интерфейс (`PortableStorageInterfaceBlock.forFluids`).
    psi = json.load(open("data/create/horizon/block/portable_storage_interface.json"))
    psi["properties"] = dict(COPPER, map_color=44)
    blocks["portable_fluid_interface"] = psi
    # Шланговый шкив (`HosePulleyBlock`): полный куб, `facing` по горизонтали.
    blocks["hose_pulley"] = {
        "template": "minecraft:stone",
        "properties": dict(COPPER, map_color=15),
        "state_properties": {"facing": {"type": "enum", "values": HORIZ}},
        "default_state": {"facing": "north"},
    }
    for id_, d in blocks.items():
        write(f"data/create/horizon/block/{id_}.json", d)
        loot(id_)
        item(id_)
    # Теги добычи: всё — кирка; интерфейс и труба в корпусе — ещё и топор.
    for tool, extra in (("pickaxe", ["glass_fluid_pipe", "encased_fluid_pipe"]), ("axe", ["portable_fluid_interface", "encased_fluid_pipe"])):
        p = f"data/minecraft/tags/block/mineable/{tool}.json"
        t = json.load(open(p))
        ids = extra + (list(blocks) if tool == "pickaxe" else [])
        for i in ids:
            if f"create:{i}" not in t["values"]:
                t["values"].append(f"create:{i}")
        write(p, t)
    print(len(blocks), "blocks")

if __name__ == "__main__":
    main()
