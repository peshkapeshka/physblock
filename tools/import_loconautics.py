"""Create: Loconautics (Lycoris; code and data MIT, pictures and models All Rights Reserved): writes the blocks and
items ported so far, brings in their recipes, loot and tags.
Nothing from its `assets` folder is copied; the game reads those from the original file.

    python tools/import_loconautics.py <Loconautics source>
"""
import json
import pathlib
import shutil
import sys

SRC = pathlib.Path(sys.argv[1]) / "src/main/resources/data"
ROOT = pathlib.Path(__file__).resolve().parent.parent
NS = "loconautics"
# `ColorOrder.ORDER`, then the plain metal.
DYES = ["white", "light_gray", "gray", "black", "brown", "red", "orange", "yellow", "lime", "green", "cyan",
        "light_blue", "blue", "purple", "magenta", "pink"]
COLORS = DYES + ["industrial"]
GRATES = ["plain", "brace", "net", "mesh", "frame", "scaffold", "lattice", "grille"]
WRAPS = ["amethyst", "copper", "diamond", "emerald", "gold", "obsidian", "redstone", "zinc"]
ITEMS = ["industrial_iron_sheet", "industrial_iron_rod"]
PARTS = ["unprocessed_reinforced_iron_sheet"]  # in no creative tab
RECIPES = ["industrial_iron_rod", "industrial_bolted_casing", "sequenced_assembly/industrial_iron_sheet"]
METALLIC = {"map_color": 6, "hardness": 3.5, "explosion_resistance": 3.5, "requires_tool": True,
            "sounds": "minecraft:netherite_block"}


def loot_now(v):
    """The loot tables of this Minecraft: one `condition` and `modifier` in place of lists, `type` in place of their names."""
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


def put(path, value):
    if "/loot_table/" in str(path).replace("\\", "/"):
        value = loot_now(value)
    path = ROOT / path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


def get(path):
    return json.loads((SRC / path).read_text(encoding="utf-8"))


def ingredient(v):
    """An ingredient as the game of today writes it."""
    if isinstance(v, dict) and v.get("type") == "neoforge:single":
        return {"fluid": v["fluid"], "amount": v["amount"]}
    if isinstance(v, dict) and len(v) == 1:
        return v["item"] if "item" in v else "#" + v["tag"]
    return v


def recipe(v):
    for key in ("ingredient",):
        if key in v:
            v[key] = ingredient(v[key])
    if "ingredients" in v:
        v["ingredients"] = [ingredient(i) for i in v["ingredients"]]
    if "key" in v:
        v["key"] = {k: ingredient(i) for k, i in v["key"].items()}
    v["sequence"] = [recipe(s) for s in v.get("sequence", [])]
    if not v["sequence"]:
        del v["sequence"]
    return v


def colored(value, color):
    return json.loads(json.dumps(value).replace("loconautics:red_", f"loconautics:{color}_").replace("dyes/red", f"dyes/{color}"))


for folder in (f"data/{NS}", f"assets/{NS}"):
    shutil.rmtree(ROOT / folder, ignore_errors=True)

for kind in GRATES:
    loot = get(f"{NS}/loot_table/blocks/red_{kind}_grate.json")
    dyed = recipe(get(f"{NS}/recipe/red_{kind}_grate_with_dye.json"))
    put(f"data/{NS}/recipe/industrial_{kind}_grate.json", recipe(get(f"{NS}/recipe/industrial_{kind}_grate.json")))
    put(f"data/{NS}/tags/item/grates/{kind}.json", {"values": [f"{NS}:{c}_{kind}_grate" for c in COLORS]})
    for color in COLORS:
        name = f"{color}_{kind}_grate"
        # `Grates.properties`, `LoconauticsBlockProperties.metallic`; glass lets light through and hides the faces
        # between two of a kind.
        put(f"data/{NS}/horizon/block/{name}.json", {
            "template": "minecraft:glass",
            "properties": METALLIC,
            "state_properties": {"wrap": {"type": "enum", "values": ["none"] + WRAPS}},
            "default_state": {"wrap": "none"}})
        put(f"data/{NS}/loot_table/blocks/{name}.json", colored(loot, color))
        # The original file has the red ones only and makes the others when it starts; these are ours, cubes with
        # the picture src/addons/loconautics/sprites.rs paints.
        model = f"{NS}:block/block/grate/{color}/{kind}"
        if color != "red":
            put(f"assets/{NS}/models/block/block/grate/{color}/{kind}.json",
                {"parent": "minecraft:block/cube_all", "render_type": "minecraft:cutout", "textures": {"all": model}})
            put(f"assets/{NS}/blockstates/{name}.json", {"multipart": [{"apply": {"model": model}}] + [
                {"when": {"wrap": w}, "apply": {"model": f"{NS}:block/block/grate/wrap/{w}"}} for w in WRAPS]})
        # `GrateItemModel`: the wrap lies over the grate.
        put(f"assets/{NS}/items/{name}.json", {"model": {"type": "minecraft:composite", "models": [
            {"type": "minecraft:model", "model": model},
            {"type": "minecraft:select", "property": "minecraft:block_state", "block_state_property": "wrap",
             "cases": [{"when": w, "model": {"type": "minecraft:model", "model": f"{NS}:item/grate_wrap/{w}"}} for w in WRAPS],
             "fallback": {"type": "minecraft:empty"}}]}})
        if color in DYES:
            put(f"data/{NS}/recipe/{name}_with_dye.json", colored(dyed, color))
# The wrap alone does not say how it is held; these are the numbers of `minecraft:block/block`.
def held(rotation, translation, scale):
    return {"rotation": rotation, "translation": translation, "scale": [scale] * 3}


for w in WRAPS:
    put(f"assets/{NS}/models/item/grate_wrap/{w}.json", {"parent": f"{NS}:block/block/grate/wrap/{w}", "gui_light": "side", "display": {
        "gui": held([30, 225, 0], [0, 0, 0], 0.625), "ground": held([0, 0, 0], [0, 3, 0], 0.25),
        "fixed": held([0, 0, 0], [0, 0, 0], 0.5), "on_shelf": held([0, 180, 0], [0, 0, 0], 1),
        "thirdperson_righthand": held([75, 45, 0], [0, 2.5, 0], 0.375),
        "firstperson_righthand": held([0, 45, 0], [0, 0, 0], 0.4),
        "firstperson_lefthand": held([0, 225, 0], [0, 0, 0], 0.4)}})
for name in ("bolted_casing", "grate"):
    put(f"data/{NS}/variant_families/{name}.json", get(f"{NS}/variant_families/{name}.json"))
for name in ITEMS + PARTS:
    put(f"data/{NS}/horizon/item/{name}.json", {"template": "minecraft:paper"})
    put(f"assets/{NS}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{name}"}})
for name in RECIPES:
    put(f"data/{NS}/recipe/{name}.json", recipe(get(f"{NS}/recipe/{name}.json")))

# The tools: only our blocks join the lists, whatever else is in them stays.
BOLTED = [f"{c}_bolted_{b}" for c in COLORS for b in
          ("casing", "encased_shaft", "encased_cogwheel", "encased_large_cogwheel", "encased_fluid_pipe")]
for tag in ("mineable/pickaxe",):
    path = ROOT / f"data/minecraft/tags/block/{tag}.json"
    v = json.loads(path.read_text(encoding="utf-8"))
    v["values"] = [x for x in v["values"] if not str(x).startswith(NS + ":")] + \
        [f"{NS}:{c}_{k}_grate" for k in GRATES for c in COLORS] + [f"{NS}:{b}" for b in BOLTED + ["transmission"]]
    path.write_text(json.dumps(v, indent=2) + "\n", encoding="utf-8", newline="\n")

# `TransmissionBlock`: one box list for each axis, and the turned one is it seen from the other end.
def boxes(axis, turned):
    out = []
    for a, b, inset in ((0, 7, 0), (7, 14, 1), (14, 16, 0)) if (axis == "x") != turned else ((9, 16, 0), (2, 9, 1), (0, 2, 0)):
        low, high = [inset] * 3, [16 - inset] * 3
        i = "xyz".index(axis)
        low[i], high[i] = a, b
        out.append([v / 16 for v in low + high])
    return out


put(f"data/{NS}/horizon/block/transmission.json", {
    "template": "minecraft:stone", "properties": {**METALLIC, "occludes": False},
    "state_properties": {"axis": {"type": "enum", "values": ["x", "y", "z"]},
                         **{k: {"type": "boolean"} for k in ("powered", "plus_side", "north", "east", "south", "west", "up", "down")}},
    "default_state": {"axis": "y", **{k: "false" for k in ("powered", "plus_side", "north", "east", "south", "west", "up", "down")}},
    "shapes": {"properties": ["axis", "plus_side"],
               "values": {f"{a},{str(t).lower()}": boxes(a, t) for a in "xyz" for t in (False, True)}}})
put(f"assets/{NS}/items/transmission.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/transmission"}})
put(f"data/{NS}/loot_table/blocks/transmission.json", get(f"{NS}/loot_table/blocks/transmission.json"))
for name in ("transmission", "reset_transmission"):
    put(f"data/{NS}/recipe/{name}.json", recipe(get(f"{NS}/recipe/{name}.json")))

put(f"data/physblock/horizon/creative_tab/{NS}.json", {
    "title": "Create: Loconautics", "icon": f"{NS}:industrial_plain_grate",
    "items": ["transmission"] + ITEMS + [f"{c}_bolted_casing" for c in ["industrial"] + DYES] + [f"{c}_{k}_grate" for k in GRATES for c in ["industrial"] + DYES]})
tab = ROOT / f"data/physblock/horizon/creative_tab/{NS}.json"
v = json.loads(tab.read_text(encoding="utf-8"))
v["items"] = [f"{NS}:{i}" for i in v["items"]]
put(tab.relative_to(ROOT), v)

# The bolted casings: Create's encased blocks with other pictures.
BOOL, AXIS = {"type": "boolean"}, {"type": "enum", "values": ["x", "y", "z"]}
SHAPES = {"encased_shaft": {"axis": AXIS}, "encased_cogwheel": {"axis": AXIS, "bottom_shaft": BOOL, "top_shaft": BOOL},
          "encased_large_cogwheel": {"axis": AXIS, "bottom_shaft": BOOL, "top_shaft": BOOL},
          "encased_fluid_pipe": {d: BOOL for d in ("down", "east", "north", "south", "up", "west")}}
# How a model that points up is laid along an axis, and one that opens to the south turned to a side.
LAID = {"x": {"x": 90, "y": 90}, "y": {}, "z": {"x": 90, "y": 180}}
TURNED = {"down": {"x": 270}, "up": {"x": 90}, "north": {"y": 180}, "south": {}, "west": {"y": 90}, "east": {"y": 270}}


def add(tag, value):
    path = ROOT / f"data/create/tags/{tag}.json"
    v = json.loads(path.read_text(encoding="utf-8"))
    v["values"] = [x for x in v["values"] if not str(x).startswith(NS + ":")] + value
    path.write_text(json.dumps(v, indent=2) + "\n", encoding="utf-8", newline="\n")


for color in COLORS:
    pre, art = f"{color}_bolted_", f"{NS}:block/block/boltedcasing/{color}"
    put(f"data/{NS}/horizon/block/{pre}casing.json", {"template": "minecraft:stone", "properties": METALLIC})
    put(f"assets/{NS}/items/{pre}casing.json", {"model": {"type": "minecraft:model", "model": f"{art}/casing"}})
    for what, props in SHAPES.items():
        inside = what.removeprefix("encased_")
        put(f"data/{NS}/horizon/block/{pre}{what}.json", {
            "template": "minecraft:stone", "item": False, "pick_item": f"create:{inside}",
            "properties": {**METALLIC, "occludes": False}, "state_properties": props,
            "default_state": {k: "y" if p is AXIS else "false" for k, p in props.items()}})
    for what in ["casing", *SHAPES]:
        put(f"data/{NS}/loot_table/blocks/{pre}{what}.json", colored(get(f"{NS}/loot_table/blocks/red_bolted_{what}.json"), color))
    if color in DYES:
        put(f"data/{NS}/recipe/{pre}casing_with_dye.json", colored(recipe(get(f"{NS}/recipe/red_bolted_casing_with_dye.json")), color))
    if color == "red":
        continue
    # The original file has these for red only.
    def model(name, parent, **textures):
        put(f"assets/{NS}/models/block/block/boltedcasing/{color}/{name}.json", {"parent": parent, "textures": {k.strip("_"): f"{art}/{t}" for k, t in textures.items()}})
    model("casing", "minecraft:block/cube_all", all="casing")
    model("shaft", "create:block/encased_shaft/block", casing="casing", opening="opening")
    model("pipe_flat", "create:block/encased_fluid_pipe/block_flat", _0="casing", particle="casing")
    model("pipe_open", "create:block/encased_fluid_pipe/block_open", _0="pipe", particle="casing")
    for cog, side in (("cogwheel", "cogwheel_side"), ("large_cogwheel", "cogwheel_side_connected")):
        for end in ("", "_top", "_bottom", "_top_bottom"):
            model(cog + end, f"create:block/encased_{cog}/block{end}", _1="casing", _4="opening", casing="casing", particle="casing", side=side)
        put(f"assets/{NS}/blockstates/{pre}encased_{cog}.json", {"variants": {
            f"axis={a},bottom_shaft={b},top_shaft={t}": {
                "model": f"{art}/{cog}" + ("_top" if t == "true" else "") + ("_bottom" if b == "true" else ""), **LAID[a]}
            for a in "xyz" for b in ("false", "true") for t in ("false", "true")}})
    put(f"assets/{NS}/blockstates/{pre}casing.json", {"variants": {"": {"model": f"{art}/casing"}}})
    put(f"assets/{NS}/blockstates/{pre}encased_shaft.json",
        {"variants": {f"axis={a}": {"model": f"{art}/shaft", "uvlock": True, **LAID[a]} for a in "xyz"}})
    put(f"assets/{NS}/blockstates/{pre}encased_fluid_pipe.json", {"multipart": [
        {"when": {d: v}, "apply": {"model": f"{art}/pipe_{m}", **t}}
        for d, t in TURNED.items() for v, m in (("true", "open"), ("false", "flat"))]})
put(f"data/{NS}/tags/item/bolted_casings.json", {"values": [f"{NS}:{c}_bolted_casing" for c in COLORS]})
for kind in ("item", "block"):
    add(f"{kind}/casing", [f"{NS}:red_bolted_casing", f"{NS}:industrial_bolted_casing"])

path = ROOT / "assets/minecraft/atlases/blocks.json"
v = json.loads(path.read_text(encoding="utf-8"))
v["sources"] = [s for s in v["sources"] if s["type"] != f"physblock:{NS}_colors"] + [{"type": f"physblock:{NS}_colors"}]
path.write_text(json.dumps(v, indent=2) + "\n", encoding="utf-8", newline="\n")
print("done")
