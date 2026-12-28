"""Create: Design n' Decor (BBB: DrMangoTea, LopyLuna, Pepa; code and data MIT, pictures, models and texts All Rights
Reserved): writes the blocks ported so far and brings in their recipes, loot and tags. Nothing from its `assets`
folder is copied; the game reads those from the original file.
The 16 extra dye colours (amber, aqua...) are left out: the original only has them beside the mod Dye Depot.

    python tools/import_design_n_decor.py <Create-Design-n-Decor source>
"""
import json
import pathlib
import re
import shutil
import sys

SRC = pathlib.Path(sys.argv[1]) / "src/generated/resources/data"
ROOT = pathlib.Path(__file__).resolve().parent.parent
NS = "dndecor"
SWITCH = [{"type": "physblock:addon", "mod": NS}]
# `DyeColor.getMapColor`
DYES = {"white": 8, "orange": 15, "magenta": 16, "light_blue": 17, "yellow": 18, "lime": 19, "pink": 20, "gray": 21,
        "light_gray": 22, "cyan": 23, "purple": 24, "blue": 25, "brown": 26, "green": 27, "red": 28, "black": 29}


# `sounds` is the block whose sounds are taken; "metal" is the gold block.
def look(color, hardness, resistance, sounds, tool=True):
    return {"map_color": color, "hardness": hardness, "explosion_resistance": resistance, "sounds": f"minecraft:{sounds}", "requires_tool": tool}


# `DnDecorStoneTypes`: what each stone takes from its base block.
STONES = {
    "stone": look(11, 1.5, 6.0, "stone"),
    "packed_mud": look(44, 1.0, 3.0, "packed_mud", False),
    "amethyst": look(24, 1.5, 1.5, "amethyst_block"),
    "netherrack": look(35, 0.4, 0.4, "netherrack"),
    "basalt": look(29, 1.25, 4.2, "basalt"),
    "blackstone": look(29, 1.5, 6.0, "stone"),
    "weathered_limestone": look(22, 0.8, 0.8, "stone"),
    "gabbro": look(44, 1.25, 6.0, "polished_deepslate"),
    "dolomite": look(36, 1.25, 6.0, "tuff"),
}
OWN_STONES = ["weathered_limestone", "gabbro", "dolomite"]
SIDES = {side: {"type": "boolean"} for side in ("north", "south", "east", "west")}
BLOCKS = {}


def block(name, properties, shape=None):
    j = {"template": {None: "minecraft:stone", "slab": "minecraft:stone_slab", "stairs": "minecraft:stone_stairs",
                      "wall": "minecraft:cobblestone_wall", "pillar": "minecraft:quartz_pillar"}[shape], "properties": properties}
    if shape == "pillar":
        j |= {"state_properties": SIDES, "default_state": {side: "false" for side in SIDES}}
    BLOCKS[name] = j


# `DnDecorBlocks`. The heavy metal sound is polished deepslate at half the pitch in the original.
DARK = look(29, 0.5, 1.5, "netherite_block", False)
block("industrial_plating_block", look(21, 3.0, 6.0, "netherite_block"))
block("zinc_bricks", look(61, 3.0, 6.0, "gold_block"))
block("zinc_checker_tiles", look(61, 3.0, 6.0, "gold_block"))
block("dark_metal_block", DARK)
block("dark_metal_plating", DARK)
block("dark_metal_block_slab", DARK, "slab")
block("dark_metal_block_stairs", DARK, "stairs")
block("dark_metal_bricks", DARK)
block("dark_metal_brick_slab", DARK, "slab")
block("dark_metal_brick_stairs", DARK, "stairs")
block("stone_metal", look(45, 1.5, 2.0, "polished_deepslate", False))
block("small_deepslate_tiles", look(59, 1.5, 6.0, "polished_deepslate"))
for color, of in DYES.items():
    block(f"{color}_dark_metal_block", DARK | {"map_color": of})
    block(f"{color}_dark_metal_plating", DARK | {"map_color": of})
    block(f"{color}_stone_metal", look(of, 1.5, 2.0, "polished_deepslate", False))
    block(f"{color}_small_deepslate_tiles", look(of, 1.5, 6.0, "polished_deepslate"))
for stone, p in STONES.items():
    if stone in OWN_STONES:
        block(stone, p)
    for whole, part in ((f"cut_{stone}", f"cut_{stone}"), (f"polished_cut_{stone}",) * 2, (f"cut_{stone}_bricks", f"cut_{stone}_brick"),
                        (f"small_{stone}_bricks", f"small_{stone}_brick")):
        block(whole, p)
        for shape in ("slab", "stairs", "wall"):
            block(f"{part}_{shape}", p, shape)
    block(f"layered_{stone}", p)
    block(f"{stone}_pillar", p, "pillar")


def loot_now(v):
    """The loot tables of this Minecraft, see tools/import_loconautics.py."""
    if isinstance(v, list):
        return [loot_now(x) for x in v]
    if not isinstance(v, dict):
        return v
    v = dict(v)
    if isinstance(v.get("condition"), str) and "type" not in v:
        v = {"type": v.pop("condition"), **v}
        if v["type"] == "minecraft:block_state_property":
            v = {"type": "minecraft:match_block", "blocks": v["block"], "state": v["properties"]}
    if isinstance(v.get("function"), str) and "type" not in v:
        v = {"type": v.pop("function"), **v}
    if "conditions" in v:
        c = v.pop("conditions")
        v["condition"] = c[0] if len(c) == 1 else {"type": "minecraft:all_of", "terms": c}
    if "functions" in v:
        f = v.pop("functions")
        v["modifier"] = f[0] if len(f) == 1 else f
    return {k: loot_now(x) for k, x in v.items()}


def ingredient(v):
    if isinstance(v, list):
        return [ingredient(i) for i in v]
    if isinstance(v, dict) and len(v) == 1:
        return v["item"] if "item" in v else "#" + v["tag"]
    return v


def recipe(v):
    for key in ("ingredient", "ingredients"):
        if key in v:
            v[key] = ingredient(v[key])
    if "key" in v:
        v["key"] = {k: ingredient(i) for k, i in v["key"].items()}
    return v


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def put(path, value):
    path = ROOT / path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


for folder in (f"data/{NS}", f"assets/{NS}"):
    shutil.rmtree(ROOT / folder, ignore_errors=True)
for name, j in BLOCKS.items():
    put(f"data/{NS}/horizon/block/{name}.json", j)
    put(f"data/{NS}/loot_table/blocks/{name}.json", loot_now(load(SRC / f"{NS}/loot_table/blocks/{name}.json")))
    put(f"assets/{NS}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{name}"}})

# Tags: only what is ported; its own ones that end up empty are left out, with the recipes that need them.
tags = {}
for file in SRC.glob("*/tags/**/*.json"):
    ns, _, kind, *rest = file.relative_to(SRC).with_suffix("").parts
    tags[ns, kind, "/".join(rest)] = [v if isinstance(v, str) else v["id"] for v in load(file)["values"]]


def kept(v, kind, seen=()):
    """Whether the entry `v` of a tag of ours stands for something here."""
    if not v.startswith("#"):
        return not v.startswith(NS + ":") or v.split(":")[1] in BLOCKS
    ns, name = v[1:].split(":")
    inner = tags.get((ns, kind, name))
    return inner is not None and v not in seen and any(kept(i, kind, (*seen, v)) for i in inner)


for (ns, kind, name), values in tags.items():
    if kind not in ("block", "item"):
        continue
    values = [v for v in values if kept(v, kind) and (ns == NS or v.lstrip("#").startswith(NS + ":"))]
    path = f"data/{ns}/tags/{kind}/{name}.json"
    if ns != NS and (ROOT / path).exists():
        old = load(ROOT / path)
        have = [v if isinstance(v, str) else v["id"] for v in old["values"]]
        # Entries of an earlier run whose block is gone fall out.
        old["values"] = [v for v, i in zip(old["values"], have) if not i.startswith(NS + ":") or i.split(":")[1] in BLOCKS] + [v for v in values if v not in have]
        put(path, old)
    elif values:
        put(path, {"values": values})

# Tags that hold only blocks of this mod.
own = {(ns, name) for (ns, kind, name), values in tags.items() if kind == "item" and all(v.lstrip("#").startswith(NS + ":") for v in values) and not (ROOT / f"data/{ns}/tags/item/{name}.json").exists() or ns == NS}
count = 0
for file in sorted((SRC / NS / "recipe").rglob("*.json")):
    j = load(file)
    if "neoforge:conditions" in j:
        continue
    items = set(re.findall(rf'"(?:item|id)": "{NS}:([a-z0-9_/]+)"', json.dumps(j)))
    needs = set(re.findall(r'"tag": "([a-z0-9_/]+:[a-z0-9_/]+)"', json.dumps(j)))
    if not items <= BLOCKS.keys() or not all(kept(f"#{t}", "item") for t in needs if tuple(t.split(":")) in own):
        continue
    name = file.relative_to(SRC / NS / "recipe").as_posix()
    put(f"data/{NS}/recipe/{name}", {"neoforge:conditions": SWITCH, **recipe(j)})
    count += 1
    for known in (SRC / NS / "advancement/recipes").glob(f"*/{name}"):
        put(f"data/{NS}/advancement/recipes/{known.relative_to(SRC / NS / 'advancement/recipes').as_posix()}", {"neoforge:conditions": SWITCH, **load(known)})
put(f"data/physblock/horizon/creative_tab/{NS}.json", {"title": "Create: Design n' Decor", "icon": f"{NS}:dark_metal_plating", "items": [f"{NS}:{n}" for n in BLOCKS]})
shutil.copyfile(pathlib.Path(sys.argv[1]) / "LICENSE", ROOT / "LICENSE-design-n-decor.txt")
print(len(BLOCKS), "blocks,", count, "recipes")
