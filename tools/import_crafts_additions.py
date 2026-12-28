"""Brings the data and pictures of Create Crafts & Additions (MRH, MIT) into this mod, in the format of this
game version. Only for what is listed in BLOCKS and ITEMS below: a recipe that needs anything else is left
out until that block exists here.
Usage: python tools/import_crafts_additions.py ../Crafts-and-Additions-source"""
import cmath, glob, json, math, os, re, shutil, sys
from collections import defaultdict
from itertools import product

import gen_ctm

SRC, NS = sys.argv[1], "createaddition"
FACING4 = {"type": "enum", "values": ["north", "east", "south", "west"]}
BOOL = {"type": "boolean"}


def number(low, high): return {"type": "enum", "values": [str(n) for n in range(low, high + 1)]}


def block(template, props=None, states=None, default=None, shape=None, **more):
    j = {"template": template}
    if props: j["properties"] = props
    if states: j["state_properties"], j["default_state"] = states, default
    if shape: j["shapes"] = {"default": [[v / 16 for v in b] for b in shape]}
    return j | more


def six(*boxes):
    """Boxes (in pixels, with the block facing up) for every `facing`."""
    turn = {"up": lambda x, y, z: (x, y, z), "down": lambda x, y, z: (x, 16 - y, z), "south": lambda x, y, z: (x, z, y), "north": lambda x, y, z: (x, z, 16 - y),
            "east": lambda x, y, z: (y, z, x), "west": lambda x, y, z: (16 - y, z, x)}
    out = {}
    for f, t in turn.items():
        out[f] = []
        for b in boxes:
            p, q = t(*b[:3]), t(*b[3:])
            out[f].append([v / 16 for v in [*map(min, p, q), *map(max, p, q)]])
    return {"properties": ["facing"], "values": out}


FACING6 = {"type": "enum", "values": ["up", "down", "north", "south", "west", "east"]}
STONE = {"hardness": 1.5, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:stone"}
METAL = {"hardness": 3.0, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:gold_block"}


def away(*boxes):
    """The shape points away from what the block sits on."""
    flip = six(*boxes)
    other = {"up": "down", "down": "up", "north": "south", "south": "north", "east": "west", "west": "east"}
    flip["values"] = {f: flip["values"][other[f]] for f in flip["values"]}
    return flip


def connector(*boxes, **states):
    return block("minecraft:stone", STONE | states.pop("props", {}), {"facing": FACING6, "mode": {"type": "enum", "values": ["push", "pull", "none", "passive"]},
        "variant": {"type": "enum", "values": ["default", "girder"]}} | states, {"facing": "north", "mode": "none", "variant": "default"} | {k: "false" for k in states}, shapes=away(*boxes))


def relay():
    """Plate and two posts: on the ground by the axis of `facing`, on a wall against the block at `facing`."""
    turn = {"north": lambda x, z: (x, z), "south": lambda x, z: (16 - x, 16 - z), "west": lambda x, z: (z, 16 - x), "east": lambda x, z: (16 - z, x)}
    out = {}
    for f, t in turn.items():
        flat = [[0, 0, 0, 16, 2, 16], [6, 0, 1, 10, 7, 5], [6, 0, 11, 10, 7, 15]]
        wall = [[0, 0, 0, 16, 16, 2], [1, 6, 0, 5, 10, 7], [11, 6, 0, 15, 10, 7]]
        for v, boxes in (("false", flat), ("true", wall)):
            out[f"{f},{v}"] = []
            for b in boxes:
                (x, z), (X, Z) = t(b[0], b[2]), t(b[3], b[5])
                out[f"{f},{v}"].append([n / 16 for n in (min(x, X), b[1], min(z, Z), max(x, X), b[4], max(z, Z))])
    return {"properties": ["facing", "vertical"], "values": out}


def blaze_burner():
    j = json.load(open("data/create/horizon/block/blaze_burner.json", encoding="utf-8"))
    return {k: v for k, v in j.items() if k != "components"} | {"default_state": {"blaze": "none", "facing": "north"}}


def pillar(*boxes):
    """Boxes (in pixels, with the axis up) for every `axis`."""
    turn = {"x": lambda x, y, z: (y, x, z), "y": lambda x, y, z: (x, y, z), "z": lambda x, y, z: (x, z, y)}
    return {"properties": ["axis"], "values": {a: [[v / 16 for v in (*t(*b[:3]), *t(*b[3:]))] for b in boxes] for a, t in turn.items()}}


def stator():
    """`StatorBlock.computeShape`"""
    world = {"x": lambda x, y, z: (-z, y, x), "y": lambda x, y, z: (x, z, -y), "z": lambda x, y, z: (x, y, z)}
    boxes = {"side": [(0, 0, 16, 6)], "corner": [(0, 0, 4, 8), (4, 0, 8, 12), (8, 4, 12, 16), (12, 8, 16, 16)]}
    out = {}
    for (a, t), roll, (kind, all) in product(world.items(), range(4), boxes.items()):
        def turned(x, y, z):
            x, y, z = x - 8, y - 8, z - 8
            for _ in range(roll): x, y = -y, x
            return [v + 8 for v in t(x, y, z)]
        out[f"{a},{roll},{kind}"] = [[v / 16 for v in (*map(min, p, q), *map(max, p, q))] for p, q in ((turned(*b[:2], 0), turned(*b[2:], 16)) for b in all)]
    return {"properties": ["axis", "roll", "type"], "values": out}


def rolled(j, roll):
    """`transform` is a word of NeoForge: `roll` quarter turns around z, put into the rotation of each part."""
    middle, q = 8 + 8j, 1j ** roll
    for e in j["elements"]:
        r = e.get("rotation") or {"angle": 0, "axis": "z", "origin": [8, 8, 8]}
        if r["axis"] != "z" and r["angle"]: raise SystemExit("a part turned around " + r["axis"])
        own = r["angle"] if r["axis"] == "z" else 0
        o, w = complex(*r["origin"][:2]), cmath.exp(1j * math.radians(own))
        p = (middle + q * (o - w * o - middle)) / (1 - q * w)
        e["rotation"] = {"origin": [round(p.real, 5), round(p.imag, 5), 8], "axis": "z", "angle": (own + 90 * roll + 180) % 360 - 180}
        for f in e["faces"].values():
            ring = ["down", "east", "up", "west"]
            if f.get("cullface") in ring: f["cullface"] = ring[(ring.index(f["cullface"]) + roll) % 4]
    return j


AXIS = {"type": "enum", "values": ["x", "y", "z"]}

BLOCKS = {
    "electric_motor": block("minecraft:stone", METAL, {"facing": FACING6, "powered": BOOL}, {"facing": "north", "powered": "false"},
                            shapes=six([0, 5, 0, 16, 11, 16], [3, 0, 3, 13, 14, 13])),
    "alternator": block("minecraft:stone", METAL, {"facing": FACING6}, {"facing": "north"}, shapes=six([0, 3, 0, 16, 13, 16], [2, 2, 2, 14, 14, 14])),
    "creative_energy": block("minecraft:stone", METAL, shape=[[1, 0, 1, 15, 16, 15], [0, 2, 0, 16, 14, 16]]),
    "connector": connector([6, 0, 6, 10, 5, 10]),
    "small_light_connector": connector([6, 0, 6, 10, 5, 10], [5, 4, 5, 11, 10, 11], powered=BOOL) | {"state_light": {"properties": ["powered"], "values": {"true": 15, "false": 0}}},
    "large_connector": connector([5, 0, 5, 11, 7, 11]),
    "redstone_relay": block("minecraft:stone", STONE, {"facing": FACING4, "powered": BOOL, "vertical": BOOL}, {"facing": "north", "powered": "false", "vertical": "false"}, shapes=relay()),
    "tesla_coil": block("minecraft:stone", METAL, {"facing": FACING6, "powered": BOOL}, {"facing": "north", "powered": "false"}, shapes=away([0, 0, 0, 16, 10, 16], [1, 0, 1, 15, 12, 15]))
    | {"state_light": {"properties": ["powered"], "values": {"true": 10, "false": 0}}},
    "modular_accumulator": block("minecraft:stone", METAL, {"bottom": BOOL, "col": number(0, 2), "row": number(0, 2), "top": BOOL, "width": number(1, 3)},
                                 {"bottom": "true", "col": "0", "row": "0", "top": "true", "width": "1"}),
    # Everything but its look is that of the Portable Fluid Interface.
    "portable_energy_interface": {k: v for k, v in json.load(open("data/create/horizon/block/portable_fluid_interface.json", encoding="utf-8")).items() if k != "components"}
    | {"properties": METAL},
    "electric_pump": block("minecraft:stone", METAL, {"facing": FACING6, "powered": BOOL, "waterlogged": BOOL}, {"facing": "north", "powered": "false", "waterlogged": "false"},
                           shapes=six([0, 5, 0, 16, 11, 16], [4, 0, 4, 12, 16, 12])),
    "servo_motor": block("minecraft:stone", METAL, {"facing": FACING6, "mode": {"type": "enum", "values": ["place", "place_returned", "never_place"]}, "powered": BOOL, "roll": number(0, 3)},
                         {"facing": "north", "mode": "place", "powered": "false", "roll": "0"}),
    # Everything but the water is that of the Blaze Burner.
    "liquid_blaze_burner": blaze_burner(),
    "electrum_block": block("minecraft:gold_block", {"map_color": 18}),
    "biomass_pellet_block": block("minecraft:dried_kelp_block", {"map_color": 27}),
    "chocolate_cake": block("minecraft:cake"),
    "honey_cake": block("minecraft:cake"),
    "barbed_wire": block("minecraft:cobweb", {"hardness": 4.0, "explosion_resistance": 4.0, "requires_tool": True},
                         {"facing": FACING4, "vertical": BOOL, "waterlogged": BOOL}, {"facing": "north", "vertical": "false", "waterlogged": "false"}),
    "rotor": block("minecraft:stone", STONE, {"axis": AXIS, "waterlogged": BOOL}, {"axis": "y", "waterlogged": "false"}, shapes=pillar([5, 0, 5, 11, 16, 11], [2, 2, 2, 14, 14, 14])),
    "stator": block("minecraft:stone", METAL, {"axis": AXIS, "roll": number(0, 3), "type": {"type": "enum", "values": ["side", "corner"]}}, {"axis": "z", "roll": "0", "type": "side"}, shapes=stator()),
    "motor_terminal": block("minecraft:stone", METAL, {"axis": AXIS}, {"axis": "y"}, shapes=pillar([1, 1, 1, 15, 15, 15], [6, 0, 6, 10, 16, 10])),
    "generator_terminal": block("minecraft:stone", METAL, {"axis": AXIS}, {"axis": "y"}, shapes=pillar([1, 1, 1, 15, 15, 15], [6, 0, 6, 10, 16, 10])),
    "rolling_mill": block("minecraft:heavy_core", {"hardness": 1.5, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:stone"},
                          {"facing": FACING4}, {"facing": "north"}, [[0, 0, 0, 16, 5, 16], [2, 0, 2, 14, 16, 14]]),
}
# Blocks without an item.
HIDDEN = {"liquid_blaze_burner"}
FUEL = {"biomass_pellet": 6400}
STACKS = {"capacitor": 16, "biomass": 16, "straw": 16, "electrum_amulet": 1}
ITEMS = ["capacitor", "diamond_grit", "diamond_grit_sandpaper", "biomass", "biomass_pellet", "electrum_amulet", "electrum_ingot", "electrum_nugget", "electrum_sheet", "zinc_sheet",
         "copper_wire", "iron_wire", "gold_wire", "electrum_wire", "spool", "copper_spool", "gold_spool", "electrum_spool", "festive_spool",
         "copper_rod", "iron_rod", "gold_rod", "electrum_rod", "brass_rod", "cake_base", "cake_base_baked", "straw"]
FLUIDS = ["seed_oil", "bioethanol"]
HAVE = {f"{NS}:{n}" for n in [*BLOCKS, *ITEMS, *FLUIDS, *(f + "_bucket" for f in FLUIDS)]}
# Recipe types that exist here.
TYPES = {"minecraft:crafting_shaped", "minecraft:crafting_shapeless", "minecraft:smoking", "create:mixing", "create:compacting", "create:filling",
         "create:crushing", "create:pressing", "create:mechanical_crafting", f"{NS}:rolling", f"{NS}:charging", f"{NS}:liquid_burning"}
SWITCH = {"type": "physblock:addon", "mod": NS}

theirs, assets = {}, {}
for r in ("generated", "main"):
    for kind, out in (("data", theirs), ("assets", assets)):
        base = f"{SRC}/src/{r}/resources/{kind}"
        for p, _, files in os.walk(base):
            for f in files:
                out[os.path.relpath(os.path.join(p, f), base).replace("\\", "/")] = os.path.join(p, f)


TAGS = {f"{NS}:" + r.split("/", 3)[3][:-5] for r in theirs if r.startswith(f"{NS}/tags/")}


def load(p):
    with open(p, encoding="utf-8-sig") as f:
        return json.load(f)


def write(p, j):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        json.dump(j, f, indent=2, ensure_ascii=False)
        f.write("\n")


def ids(j):
    """Every name of this mod in a file."""
    if isinstance(j, dict): return set().union(*map(ids, j.values())) if j else set()
    if isinstance(j, list): return set().union(*map(ids, j)) if j else set()
    return {j.lstrip("#")} if isinstance(j, str) and j.lstrip("#").startswith(NS + ":") else set()


def ingredient(v):
    if isinstance(v, list): return [ingredient(x) for x in v]
    if v.get("type") == "neoforge:tag": return {"amount": v["amount"], "tag": v["tag"]}
    if v.get("type") in ("neoforge:single", "fluid_stack"): return {"amount": v["amount"], "fluid": v["fluid"]}
    if v.get("type"): raise SystemExit("an ingredient this script does not know: " + json.dumps(v))
    return "#" + v["tag"] if "tag" in v else v["item"]


def recipe(j):
    j = dict(j)
    if "key" in j: j["key"] = {k: ingredient(v) for k, v in j["key"].items()}
    if "ingredients" in j: j["ingredients"] = ingredient(j["ingredients"])
    if "ingredient" in j: j["ingredient"] = ingredient(j["ingredient"])
    return j


def loot(j):
    pools = []
    for pool in j.get("pools", []):
        if set(pool) - {"rolls", "bonus_rolls", "entries", "conditions"} or any(set(e) - {"type", "name"} for e in pool["entries"]) \
                or [c["condition"] for c in pool.get("conditions", [])] not in ([], ["minecraft:survives_explosion"]):
            raise SystemExit("a loot table this script does not know: " + json.dumps(j))
        q = {"rolls": pool["rolls"], "entries": pool["entries"]}
        if pool.get("conditions"): q["condition"] = {"type": "minecraft:survives_explosion"}
        pools.append(q)
    return {"type": j["type"], "pools": pools}


for d in (f"data/{NS}", f"assets/{NS}"):
    shutil.rmtree(d, ignore_errors=True)

for n, j in BLOCKS.items():
    write(f"data/{NS}/horizon/block/{n}.json", j)
for n in ITEMS:
    j = {"template": "minecraft:paper"}
    if n in STACKS: j["max_stack_size"] = STACKS[n]
    if n == "diamond_grit_sandpaper":  # diamond_grit_sandpaper_uses
        j = {**j, "max_stack_size": 1, "components": {"minecraft:max_damage": 1024, "minecraft:damage": 0, "minecraft:enchantable": {"value": 1}}}
    if n in FUEL: j["components"] = {"minecraft:cooking_fuel": {"burn_time": FUEL[n], "speed_multiplier": 1.0}}
    write(f"data/{NS}/horizon/item/{n}.json", j)
for n in FLUIDS:
    write(f"data/{NS}/horizon/fluid/{n}.json", {"sprite": f"{NS}:fluid/{n}_still", "world": {"tick_delay": 15, "drop_off": 2, "slope_find_distance": 4,  # theirs: 6, the game takes at most 4
        "source_conversion": False, "bucket": True}})

write(f"data/{NS}/horizon/mob_effect/shocking.json", {"category": "harmful", "color": 15453236, "attribute_modifiers": [
    {"attribute": "minecraft:movement_speed", "id": f"{NS}:shocking", "amount": -100.0, "operation": "add_multiplied_total"}]})

skipped, kept, recipes = [], 0, set()
for rel, p in sorted(theirs.items()):
    if "/recipe/" not in rel: continue
    j = load(p)
    # "If there is such a liquid": without one the recipe does nothing anyway.
    conds = [c for c in j.get("neoforge:conditions", []) if c["type"] != f"{NS}:has_fluid_tag"]
    if "/compat/" in rel or j.get("type") not in TYPES or ids(j.get("results", j.get("result"))) - HAVE \
            or ids({k: v for k, v in j.items() if k != "type"}) - HAVE - TAGS:
        skipped.append(rel)
        continue
    j = recipe(j)
    j.pop("neoforge:conditions", None)
    ns, rest = rel.split("/recipe/")
    out = {"neoforge:conditions": [SWITCH, *conds], **j}
    # What they add under Create's own name goes under theirs, so that Create's files stay as they are.
    name = rest if ns == NS else f"{ns}/{rest}"
    write(f"data/{NS}/recipe/{name}", out)
    recipes.add(f"{NS}:{name[:-5]}")
    kept += 1
for rel, p in sorted(theirs.items()):
    if rel.startswith(f"{NS}/loot_table/blocks/") and os.path.basename(rel)[:-5] in BLOCKS:
        write("data/" + rel, loot(load(p)))
    elif rel.startswith((f"{NS}/damage_type/barbed_wire", f"{NS}/damage_type/tesla_coil")):
        write("data/" + rel, load(p))
    elif rel.startswith(f"{NS}/advancement/recipes/"):
        j = load(p)
        if set(j["rewards"]["recipes"]) <= recipes:
            for c in j["criteria"].values():
                for i in c["conditions"].get("items", []):
                    if isinstance(i, dict) and isinstance(i.get("items"), list) and len(i["items"]) == 1: i["items"] = i["items"][0]
                if isinstance(c["conditions"].get("recipe"), str): c["conditions"]["recipes"] = c["conditions"].pop("recipe")
            write("data/" + rel, {"neoforge:conditions": [SWITCH], **j})
    elif "/tags/" in rel and rel.split("/")[0] in ("c", "minecraft", "create", NS):
        old = load(f"data/{rel}")["values"] if os.path.exists(f"data/{rel}") else []
        name = lambda v: v["id"] if isinstance(v, dict) else v
        new = [v for v in load(p)["values"] if name(v) in HAVE or name(v).startswith(("#", "minecraft:", "create:"))]
        new = [v for v in new if name(v) not in map(name, old)]
        if new: write(f"data/{rel}", {"values": old + new})

# Only the models and pictures of what is ported, or named in the code: several of the others have the shape of a
# model of Create, which may not be passed on.
def refs(text): return set(re.findall(NS + r":([a-z0-9_/]+)", text))
code = "".join(open(p, encoding="utf-8").read() for p in glob.glob("src/addons/crafts*", recursive=True) + glob.glob("src/addons/crafts/*") if p.endswith(".rs"))
SHEETS = {"block": "accumulator", "block_top": "accumulator_top"}
CTM = "assets/physblock/optifine/ctm/physblock_crafts"
todo = {f"block/modular_accumulator/{n}_connected" for n in SHEETS} | {f"item/{n}" for n in [*ITEMS, *BLOCKS, *(f + "_bucket" for f in FLUIDS)]} | {r for r in refs(code) if "/" in r} | {f"fluid/{n}_{k}" for n in FLUIDS for k in ("still", "flow")}
for n in BLOCKS:
    if f"{NS}/blockstates/{n}.json" in assets: todo |= refs(open(assets[f"{NS}/blockstates/{n}.json"], encoding="utf-8").read())
used = set()
while todo:
    r = todo.pop()
    for rel in (f"{NS}/models/{r}.json", f"{NS}/textures/{r}.png", f"{NS}/textures/{r}.png.mcmeta"):
        if rel in assets and rel not in used:
            used.add(rel)
            if rel.endswith(".json"): todo |= refs(open(assets[rel], encoding="utf-8").read())
shape = lambda p: json.dumps([[e["from"], e["to"]] for e in load(p).get("elements", [])])
every = glob.glob("../Create-mc1.21.1-dev/src/main/resources/assets/create/models/**/*.json", recursive=True)
theirs = {shape(p): p for p in every}
for d in ("models", "textures"): shutil.rmtree(f"assets/{NS}/{d}", ignore_errors=True)
# A model that is one of Create's with other pictures refers to it, in the file of Create the player has.
def parent_of(rel):
    """Create's model of the same form, if at most one side (hidden in all of them) shows another part of the picture."""
    j = load(assets[rel])
    for p in every:
        its = load(p).get("elements", [])
        if not its or json.dumps([[e["from"], e["to"]] for e in j.get("elements", [])]) != json.dumps([[e["from"], e["to"]] for e in its]): continue
        faces = [(e["faces"].get(f), q["faces"].get(f)) for e, q in zip(j["elements"], its) for f in e["faces"].keys() | q["faces"].keys()]
        if sum(x != y for x, y in faces) <= 1: return "create:" + p.replace("\\", "/").split("/models/")[1][:-5]
SAME = {rel: found for rel in used if "/models/" in rel and (found := parent_of(rel))}
for rel in sorted(used):
    if "/models/" in rel and shape(assets[rel]) in theirs and len(load(assets[rel]).get("elements", [])) > 1 and rel not in SAME: print("SHAPE OF CREATE:", rel, theirs[shape(assets[rel])].split("models")[-1])

# Blockstates, models, pictures, sounds, texts.
for rel, p in sorted(assets.items()):
    kind, name = rel.split("/")[1:3] if rel.count("/") > 1 else (rel.split("/")[1], "")
    if rel.split("/")[0] != NS or kind in ("ponder", "sounds", "atlases") or kind == "sounds.json": continue
    if rel.endswith(".py"): continue
    if kind in ("models", "textures") and rel not in used and not rel.startswith((f"{NS}/textures/gui/", f"{NS}/textures/mob_effect/")): continue
    if kind == "blockstates" and name[:-5] not in BLOCKS: continue
    if rel.endswith("liquid_blaze_burner/block.json"):
        # The cage is the one of Create.
        write(f"assets/{rel}", {"parent": "create:block/blaze_burner/block"})
        continue
    if rel in SAME:
        write(f"assets/{rel}", {"parent": SAME[rel], "textures": load(p)["textures"]})
        continue
    os.makedirs(os.path.dirname(f"assets/{rel}"), exist_ok=True)
    shutil.copyfile(p, f"assets/{rel}")
    if rel.endswith("electric_pump/block_pump_partial.json"):
        # Its two sides without a picture are never seen, and here a picture is named with "#".
        j = load(p)
        for e in j["elements"]:
            e["faces"] = {f: {**v, "texture": "#" + v["texture"]} for f, v in e["faces"].items() if v["texture"] != "#missing"}
        write(f"assets/{rel}", j)
    if m := re.search(r"/stator/block_(side|corner)_r(\d+).json$", rel):
        write(f"assets/{rel}", rolled(load(assets[f"{NS}/models/block/stator/block_{m[1]}.json"]), int(m[2]) // 90))
    if rel.endswith("blockstates/rotor.json"):
        # The block itself shows nothing: its shaft and its body turn.
        write(f"assets/{rel}", {"variants": {"": {"model": f"{NS}:block/rotor/static"}}})
        write(f"assets/{NS}/models/block/rotor/static.json", {"textures": {"particle": f"{NS}:block/rotor/block"}})
    # Models that hold a whole model of Create beside their own parts: that half comes from the player's Create.
    if rel.endswith(("electric_pump/block.json", "electric_pump/item.json")):
        j = load(p); j["elements"] = j["elements"][2:]
        write(f"assets/{rel}", j)
        pic = j["textures"]["0"]
        ends = {"parent": "create:block/mechanical_pump/block", "textures": {"4": pic, "particle": pic}}
        if "display" in j: ends["display"] = j["display"]
        write(f"assets/{rel[:-5]}_ends.json", ends)
    if rel.endswith("entity/liquid_hat.json"):
        j = load(p); j["elements"] = [e for e in j["elements"] if any(f["texture"] != "#1" for f in e["faces"].values())]
        pic = j["textures"].pop("1")
        write(f"assets/{rel[:-5]}_cans.json", j)
        write(f"assets/{rel}", {"parent": "create:entity/train_hat", "textures": {"0": pic, "particle": pic}})
    if rel.endswith("blockstates/electric_pump.json"):
        write(f"assets/{rel}", {"multipart": [{"when": dict(k.split("=") for k in when.split(",")), "apply": {**v, "model": v["model"] + end}}
            for when, v in load(p)["variants"].items() for end in ("", "_ends")]})
    if rel.endswith("servo_motor/block_rolled.json"):
        # `transform` is a word of NeoForge: a quarter turn around z.
        j = load(assets[f"{NS}/models/block/servo_motor/block.json"])
        for e in j["elements"]: e["rotation"] = {"origin": [8, 8, 8], "axis": "z", "angle": 90}
        write(f"assets/{rel}", j)
for n in [*ITEMS, *(b for b in BLOCKS if b not in HIDDEN), *(f + "_bucket" for f in FLUIDS)]:
    if f"{NS}/models/item/{n}.json" not in assets: print("no item model:", n)
    write(f"assets/{NS}/items/{n}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{n}"}})
write(f"assets/{NS}/items/electric_pump.json", {"model": {"type": "minecraft:composite", "models": [
    {"type": "minecraft:model", "model": f"{NS}:item/electric_pump"}, {"type": "minecraft:model", "model": f"{NS}:block/electric_pump/item_ends"}]}})
# Their creative tab (items in the order they were registered), and the pictures of the fluids.
write(f"data/physblock/horizon/creative_tab/{NS}.json", {"title": "Create Crafts & Additions", "icon": f"{NS}:rolling_mill",
    "items": [f"{NS}:{n}" for n in [*(b for b in BLOCKS if b not in HIDDEN), *ITEMS, *(f + "_bucket" for f in FLUIDS)]]})
# `ModularAccumulatorCTBehaviour`: the state of a block says all about its neighbours, so each tile is a fixed one.
rules = defaultdict(list)
for w, bottom, top in product(range(1, 4), (False, True), (False, True)):
    for x, z in product(range(w), repeat=2):
        near = {"west": x > 0, "east": x < w - 1, "north": z > 0, "south": z < w - 1, "down": not bottom, "up": not top}
        near = {gen_ctm.VECTORS[d] for d, joined in near.items() if joined}
        for side in gen_ctm.VECTORS:
            h, v = gen_ctm.frame(side)
            tile = gen_ctm.rectangle({"left": gen_ctm.neg(h) in near, "right": h in near, "up": v in near, "down": gen_ctm.neg(v) in near})
            s = f"{NS}:modular_accumulator:bottom={bottom}:col={x}:row={z}:top={top}:width={w}".lower()
            rules["block_top" if side in ("up", "down") else "block", side, tile].append(s)
shutil.rmtree(CTM, ignore_errors=True)
os.makedirs(CTM)
for (sheet, side, tile), states in rules.items():
    with open(f"{CTM}/{SHEETS[sheet]}_{side}_{tile}.properties", "w", encoding="utf-8", newline="\n") as f:
        f.write(f"# Made by tools/import_crafts_additions.py\nmatchBlocks={' '.join(states)}\nmatchTiles={NS}:block/modular_accumulator/{sheet}\n"
                f"method=fixed\nfaces={side}\norient=none\ntiles=physblock:gui/atlases/crafts_ctm/physblock/{SHEETS[sheet]}/{tile}\n")
write("assets/physblock/atlases/crafts_ctm.json", {"sources": [{"type": "minecraft:unstitch", "resource": f"{NS}:block/modular_accumulator/{sheet}_connected", "divisor_x": 4, "divisor_y": 4,
    "regions": [{"sprite": f"physblock:{name}/{t}", "x": t % 4, "y": t // 4, "width": 1, "height": 1} for t in sorted({k[2] for k in rules if k[0] == sheet})]} for sheet, name in SHEETS.items()]})
ATLAS = "assets/minecraft/atlases/blocks.json"
j = load(ATLAS)
have = {s.get("resource") for s in j["sources"]}
j["sources"] += [{"type": "minecraft:single", "resource": r} for n in FLUIDS for r in (f"{NS}:fluid/{n}_still", f"{NS}:fluid/{n}_flow") if r not in have]
j["sources"] += [{"type": "minecraft:single", "resource": r} for r in (f"{NS}:entity/liquid_hat", f"{NS}:entity/soda_can") if r not in have]
write(ATLAS, j)
print(kept, "recipes,", len(skipped), "left out")
if "-v" in sys.argv: print("\n".join(s for s in skipped if "/compat/" not in s and "/charging/" not in s and "/liquid_burning/" not in s))
