"""Brings the data, pictures and sounds of Farmer's Delight (vectorwing, MIT) into this mod, in the format of this
game version. Food values, items and their classes are read from its Java files. Only for the blocks listed in
BLOCKS below: a recipe that needs anything else is left out until that block exists here.
Usage: python tools/import_farmers_delight.py ../Farmers-Delight-source"""
import json, os, re, shutil, sys

SRC, NS = sys.argv[1], "farmersdelight"
JAVA = f"{SRC}/src/main/java/vectorwing/farmersdelight/common"
SWITCH = {"type": "physblock:addon", "mod": NS}
FACING4 = {"type": "enum", "values": ["north", "east", "south", "west"]}
FACING6 = {"type": "enum", "values": ["down", "up", "north", "south", "west", "east"]}
BOOL = {"type": "boolean"}


def ages(n): return {"type": "integer", "min": 0, "max": n}
def box(*b): return [v / 16 for v in b]


def block(template, props=None, states=None, default=None, shape=None, **more):
    j = {"template": template}
    if props: j["properties"] = props
    if states: j["state_properties"], j["default_state"] = states, default
    # The template's own water state.
    if template == "minecraft:heavy_core":
        for part in (j.get("state_properties"), j.get("default_state")):
            if part: part.pop("waterlogged", None)
    if shape: j["shapes"] = {"default": [box(*b) for b in shape]}
    return j | more


def crop(seed, heights):
    return block("minecraft:wheat", item=False, pick_item=f"{NS}:{seed}",
                 shapes={"properties": ["age"], "values": {str(i): [box(0, 0, 0, 16, h, 16)] for i, h in enumerate(heights)}})


def by(prop, n, f): return {"properties": [prop], "values": {str(i): f(i) for i in range(n)}}


CRATE = block("minecraft:oak_planks", {"hardness": 2.0, "explosion_resistance": 3.0, "sounds": "minecraft:oak_planks"})
METAL = {"hardness": 0.5, "explosion_resistance": 6.0, "sounds": "minecraft:lantern", "requires_tool": False, "occludes": False, "map_color": 6}
WILD = dict(shape=[(2, 0, 2, 14, 13, 14)])
CABINET_SOUND = {"cherry": "minecraft:cherry_planks", "bamboo": "minecraft:bamboo_planks", "crimson": "minecraft:crimson_planks", "warped": "minecraft:crimson_planks"}
# `PieBlock`: bites go from the west side of a pie that faces north; `FeastBlock`: a low box that gets lower.
BLOCKS = {
    "stove": block("minecraft:bricks", {"random_ticks": False}, {"facing": FACING4, "lit": BOOL}, {"facing": "north", "lit": "false"},
                   state_light={"properties": ["lit"], "values": {"true": 13, "false": 0}}),
    "cooking_pot": block("minecraft:heavy_core", METAL, {"facing": FACING4, "support": {"type": "enum", "values": ["none", "tray", "handle"]}, "waterlogged": BOOL},
                         {"facing": "north", "support": "none", "waterlogged": "false"}, components={"minecraft:max_stack_size": 1},
                         shapes={"properties": ["support"], "values": {"none": [box(2, 0, 2, 14, 10, 14)], "handle": [box(2, 0, 2, 14, 10, 14)],
                                                                       "tray": [box(2, 0, 2, 14, 10, 14), box(0, -1, 0, 16, 0, 16)]}}),
    "cutting_board": block("minecraft:heavy_core", {"hardness": 2.0, "explosion_resistance": 2.0, "sounds": "minecraft:oak_planks", "requires_tool": False, "occludes": False, "map_color": 13},
                           {"facing": FACING4, "waterlogged": BOOL}, {"facing": "north", "waterlogged": "false"}, [(1, 0, 1, 15, 1, 15)]),
    **{f"{n}_crate": CRATE for n in ("carrot", "potato", "beetroot", "cabbage", "tomato", "onion")},
    "rice_bale": block("minecraft:oak_planks", {"hardness": 0.5, "explosion_resistance": 0.5, "sounds": "minecraft:hay_block", "map_color": 18}, {"facing": FACING6}, {"facing": "up"}),
    "rice_bag": block("minecraft:white_wool"),
    "straw_bale": block("minecraft:hay_block"),
    **{f"{w}_cabinet": block("minecraft:barrel", {"sounds": CABINET_SOUND[w]} if w in CABINET_SOUND else None)
       for w in ("oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "bamboo", "crimson", "warped")},
    "canvas_rug": block("minecraft:white_carpet", {"hardness": 0.2, "sounds": "minecraft:short_grass"}),
    "cabbages": crop("cabbage_seeds", (2, 3, 5, 7, 8, 9, 9, 10)),
    "onions": crop("onion", range(2, 10)),
    "sandy_shrub": block("minecraft:dead_bush", {"sounds": "minecraft:short_grass"}, **WILD),
    "wild_cabbages": block("minecraft:dandelion", **WILD), "wild_onions": block("minecraft:dandelion", **WILD),
    "wild_tomatoes": block("minecraft:dandelion", **WILD), "wild_carrots": block("minecraft:dandelion", **WILD),
    "wild_potatoes": block("minecraft:dandelion", **WILD), "wild_beetroots": block("minecraft:dandelion", **WILD),
}
# Items that plant a block, and the ones whose block is not here yet.
PLANTS = {"cabbage_seeds": "cabbages", "onion": "onions"}
# class: what this script knows how to make an item of. The others are left out and printed.
PLAIN = {"Item", "ConsumableItem", "DrinkableItem", "ItemNameBlockItem", "MilkBottleItem", "HotCocoaItem", "MelonJuiceItem", "PopsicleItem", "RiceItem"}
# uses, mining speed, attack bonus, enchantability, what repairs it, what it cannot mine (Tiers, ModMaterials.FLINT)
TIERS = {"FLINT": (131, 4.0, 1.0, 5, "minecraft:flint"), "IRON": (250, 6.0, 2.0, 14, "#minecraft:iron_tool_materials"), "DIAMOND": (1561, 8.0, 3.0, 10, "#minecraft:diamond_tool_materials"),
         "NETHERITE": (2031, 9.0, 4.0, 15, "#minecraft:netherite_tool_materials"), "GOLD": (32, 12.0, 0.0, 22, "#minecraft:gold_tool_materials")}
EFFECTS = {"CONFUSION": "nausea", "MOVEMENT_SPEED": "speed"}
TYPES = {"minecraft:crafting_shaped", "minecraft:crafting_shapeless", "minecraft:smelting", "minecraft:smoking", "minecraft:campfire_cooking", "minecraft:blasting",
         "minecraft:smithing_transform", f"{NS}:cutting", f"{NS}:cooking"}


def load(p):
    with open(p, encoding="utf-8-sig") as f:
        return json.load(f)


def write(p, j):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        json.dump(j, f, indent=2, ensure_ascii=False)
        f.write("\n")


def java(p):
    with open(f"{JAVA}/{p}", encoding="utf-8") as f:
        return re.sub(r"//[^\n]*|/\*.*?\*/", "", f.read(), flags=re.S)


# ---- food
foods, src = {}, java("FoodValues.java")
TICKS = {k: int(v) for k, v in re.findall(r"int (\w+_DURATION) = (\d+)", src)}
def ticks(s): return TICKS[s] if s in TICKS else int(s)
for name, body in re.findall(r"FoodProperties (\w+) = (.*?);", src, re.S):
    num = lambda f: float((re.search(rf"\.{f}\(([\d.]+)f?\)", body, re.I) or [0, "0"])[1])
    food = {"nutrition": int(num("nutrition")), "saturation": round(num("nutrition") * num("saturationModifier") * 2, 4)}
    if ".alwaysEdible()" in body: food["can_always_eat"] = True
    eat = {"consume_seconds": 0.8} if ".fast()" in body else {}
    effects = []
    for call, chance in re.findall(r"\.effect\(\(\) -> (.*?), ([\d.]+)F\)", body, re.S):
        if m := re.match(r"nourishment\((\w+)\)", call): e = {"id": f"{NS}:nourishment", "duration": ticks(m[1]), "ambient": False, "show_particles": False}
        elif m := re.match(r"new MobEffectInstance\((ModEffects|MobEffects)\.(\w+), (\w+), (\d)(.*)\)", call):
            e = {"id": (NS if m[1] == "ModEffects" else "minecraft") + ":" + EFFECTS.get(m[2], m[2].lower()), "duration": ticks(m[3])}
            if int(m[4]): e["amplifier"] = int(m[4])
            if m[5].replace(" ", "") == ",false,false": e |= {"ambient": False, "show_particles": False}
        else: raise SystemExit(f"an effect this script does not know: {name} {call}")
        effects.append({"type": "minecraft:apply_effects", "effects": [e]} | ({} if float(chance) == 1 else {"probability": float(chance)}))
    if body.count(".effect(") != len(effects): raise SystemExit(f"an effect was missed in {name}")
    if effects: eat["on_consume_effects"] = effects
    left = re.search(r"usingConvertsTo\(Items\.(\w+)\)", body)
    foods[name] = (food, eat, left and left[1].lower())

# ---- items
items, left_out, order = {}, [], []
src = java("registry/ModItems.java")
for const, name, rest in re.findall(r"Supplier<Item> (\w+) = register(?:WithTab|Hidden)\(\"(\w+)\",\s*\(\) -> new (.*?)\);\s*(?=public|@|\})", src, re.S):
    cls = re.match(r"\w+", rest)[0]
    rest = re.sub(r"\s+", " ", rest)
    order.append(name)
    if cls == "KnifeItem":
        uses, speed, bonus, ench, repair = TIERS[re.search(r"(?:Tiers|ModMaterials)\.(\w+)", rest)[1]]
        c = {"minecraft:max_damage": uses, "minecraft:damage": 0, "minecraft:enchantable": {"value": ench},
             "minecraft:repairable": {"items": repair}, "minecraft:weapon": {},
             "minecraft:tool": {"rules": [{"blocks": f"#{NS}:mineable/knife", "speed": speed, "correct_for_drops": True}], "can_destroy_blocks_in_creative": False},
             "minecraft:attribute_modifiers": [
                 {"type": "minecraft:attack_damage", "id": "minecraft:base_attack_damage", "amount": 0.5 + bonus, "operation": "add_value", "slot": "mainhand"},
                 {"type": "minecraft:attack_speed", "id": "minecraft:base_attack_speed", "amount": -2.0, "operation": "add_value", "slot": "mainhand"}]}
        if "fireResistant" in rest: c["minecraft:damage_resistant"] = {"types": "#minecraft:is_fire"}
        items[name] = {"template": "minecraft:paper", "max_stack_size": 1, "components": c}
        continue
    if cls not in PLAIN or (cls in ("ItemNameBlockItem", "RiceItem") and name not in PLANTS):
        if cls != "BlockItem": left_out.append(f"{name} ({cls})")
        if cls not in ("ItemNameBlockItem", "RiceItem"): continue
    j, c = {"template": "minecraft:paper"}, {}
    drink = "drinkItem()" in rest
    remainder = "bowl" if "bowlFoodItem(" in rest else "glass_bottle" if drink else None
    if m := re.search(r"craftRemainder\(Items\.(\w+)\)", rest): remainder = m[1].lower()
    if remainder: j["crafting_remainder"] = f"minecraft:{remainder}"
    if "bowlFoodItem(" in rest or drink: j["max_stack_size"] = 16
    if m := re.search(r"stacksTo\((\d+)\)", rest): j["max_stack_size"] = int(m[1])
    if m := re.search(r"FoodValues\.(\w+)", rest):
        food, eat, back = foods[m[1]]
        c["minecraft:food"], c["minecraft:consumable"] = food, dict(eat)
        remainder = remainder or back
    if drink: c["minecraft:consumable"] = {"consume_seconds": 1.6, "animation": "drink", "sound": "minecraft:entity.generic.drink", "has_consume_particles": False} | c.get("minecraft:consumable", {})
    if "minecraft:consumable" in c and remainder: c["minecraft:use_remainder"] = {"id": f"minecraft:{remainder}"}
    if name in PLANTS: j["template"], j["block"] = "minecraft:wheat_seeds", f"{NS}:{PLANTS[name]}"
    if c: j["components"] = c
    items[name] = j

HAVE = {f"{NS}:{n}" for n in [*items, *(b for b, j in BLOCKS.items() if j.get("item", True))]}
OWN_BLOCKS = {f"{NS}:{b}" for b in BLOCKS}

theirs, assets = {}, {}
for r in ("generated", "main"):
    for kind, out in (("data", theirs), ("assets", assets)):
        base = f"{SRC}/src/{r}/resources/{kind}"
        for p, _, files in os.walk(base):
            for f in files:
                out[os.path.relpath(os.path.join(p, f), base).replace("\\", "/")] = os.path.join(p, f)
TAGS = {f"{NS}:" + r.split("/", 3)[3][:-5] for r in theirs if r.startswith(f"{NS}/tags/")}


def ids(j):
    if isinstance(j, dict): return set().union(*map(ids, j.values())) if j else set()
    if isinstance(j, list): return set().union(*map(ids, j)) if j else set()
    return {j.lstrip("#")} if isinstance(j, str) and j.lstrip("#").startswith(NS + ":") else set()


def ingredient(v):
    if isinstance(v, list):
        # A tool is asked for by what it can do or by tag; the tag names the same tools.
        v = [x for x in v if x.get("type") != f"{NS}:item_ability"] if len(v) > 1 else v
        return ingredient(v[0]) if len(v) == 1 else [ingredient(x) for x in v]
    if v.get("type") == f"{NS}:item_ability":
        return {"axe_dig": "#minecraft:axes", "axe_strip": "#minecraft:axes", "pickaxe_dig": "#minecraft:pickaxes", "shovel_dig": "#minecraft:shovels", "shears_dig": "minecraft:shears", "knife_dig": "#c:tools/knife"}[v["action"]]
    if v.get("type") == "neoforge:difference": return {"type": "neoforge:difference", "base": ingredient(v["base"]), "subtracted": ingredient(v["subtracted"])}
    if v.get("type") == "neoforge:compound":
        out = []
        for x in map(ingredient, v["children"]): out += x if isinstance(x, list) else [x]
        return out
    if v.get("type"): raise SystemExit("an ingredient this script does not know: " + json.dumps(v))
    return "#" + v["tag"] if "tag" in v else v["item"]


def recipe(j):
    j = dict(j)
    if "key" in j: j["key"] = {k: ingredient(v) for k, v in j["key"].items()}
    if "ingredients" in j: j["ingredients"] = [ingredient(x) for x in j["ingredients"]]
    for k in ("ingredient", "tool", "base", "addition", "template"):
        if k in j: j[k] = ingredient(j[k])
    return j


def condition(c):
    t = c["condition"]
    if t == "minecraft:block_state_property": return {"type": "minecraft:match_block", "blocks": c["block"], "state": c["properties"]}
    if t == "neoforge:can_item_perform_ability" and c["ability"] == "shears_harvest": return "minecraft:tool/can_shear"
    if t == "minecraft:inverted": return {"type": t, "term": condition(c["term"])}
    if t in ("minecraft:survives_explosion", "minecraft:random_chance", "minecraft:location_check", "minecraft:match_tool"):
        return {"type": t} | {k: v for k, v in c.items() if k != "condition"}
    raise SystemExit("a loot condition this script does not know: " + json.dumps(c))


def loot(j):
    """Lists of conditions and functions became one `condition` and one `modifier`."""
    if isinstance(j, list): return [loot(x) for x in j]
    if not isinstance(j, dict): return j
    out = {}
    for k, v in j.items():
        if k == "conditions":
            if v: out["condition"] = condition(v[0]) if len(v) == 1 else {"type": "minecraft:all_of", "terms": [condition(c) for c in v]}
        elif k == "functions":
            f = [{"type": x["function"]} | {a: b for a, b in x.items() if a not in ("function", "add")} for x in v]
            if any(set(x) & {"conditions"} for x in v): raise SystemExit("a loot function with a condition: " + json.dumps(v))
            if f: out["modifier"] = f[0] if len(f) == 1 else f
        elif k == "bonus_rolls" and v == 0: pass
        else: out[k] = loot(v)
    return out


for d in (f"data/{NS}", f"assets/{NS}"): shutil.rmtree(d, ignore_errors=True)
for n, j in BLOCKS.items(): write(f"data/{NS}/horizon/block/{n}.json", j)
for n, j in items.items(): write(f"data/{NS}/horizon/item/{n}.json", j)

write(f"data/{NS}/horizon/menu/cooking_pot.json", {"slots": 8, "data_slots": 3, "results": [7]})
write(f"data/{NS}/horizon/mob_effect/nourishment.json", {"category": "beneficial", "color": 0xF3B300})
write(f"data/{NS}/horizon/mob_effect/comfort.json", {"category": "beneficial", "color": 14545909})
skipped, recipes = [], set()
for rel, p in sorted(theirs.items()):
    if not rel.startswith(f"{NS}/recipe/"): continue
    j = load(p)
    conds = j.pop("neoforge:conditions", [])
    used = ids({k: v for k, v in j.items() if k not in ("type", "sound")} | {"tool": []})
    if "/integration/" in rel or j.get("type") not in TYPES or used - HAVE - TAGS:
        skipped.append(rel)
        continue
    write("data/" + rel, {"neoforge:conditions": [SWITCH, *conds], **recipe(j)})
    recipes.add(f"{NS}:" + rel.split("/recipe/")[1][:-5])
for rel, p in sorted(theirs.items()):
    if rel.startswith(f"{NS}/loot_table/blocks/") and os.path.basename(rel)[:-5] in BLOCKS:
        write("data/" + rel, loot(load(p)))
    elif rel.startswith(f"{NS}/damage_type/"): write("data/" + rel, load(p))
    elif rel.startswith(f"{NS}/advancement/recipes/"):
        j = load(p)
        if set(j["rewards"]["recipes"]) <= recipes and not ids({k: v for k, v in j["criteria"].items() if k != "has_the_recipe"}) - HAVE - TAGS:
            for c in j["criteria"].values():
                for i in c["conditions"].get("items", []):
                    if isinstance(i, dict) and isinstance(i.get("items"), list) and len(i["items"]) == 1: i["items"] = i["items"][0]
                if isinstance(c["conditions"].get("recipe"), str): c["conditions"]["recipes"] = c["conditions"].pop("recipe")
            conds = j.pop("neoforge:conditions", [])
            write("data/" + rel, {"neoforge:conditions": [SWITCH, *conds], **j})
    elif "/tags/" in rel and rel.split("/")[0] in ("c", "minecraft", "create", NS) and rel.split("/")[2] in ("block", "item"):
        have = OWN_BLOCKS if rel.split("/")[2] == "block" else HAVE
        name = lambda v: v["id"] if isinstance(v, dict) else v
        old = load(f"data/{rel}")["values"] if os.path.exists(f"data/{rel}") else []
        new = [v for v in load(p)["values"] if name(v) in have or name(v).startswith(("#", "minecraft:", "create:"))]
        new = [v for v in new if name(v) not in map(name, old)]
        if new or rel.startswith(NS): write(f"data/{rel}", {"values": old + new})

# ---- the wild crops' patches (`WildCropFeature`): sixty-four tries each, the wild crop itself two blocks closer in.
LEVEL = os.path.expandvars("$APPDATA/horizon-launcher/versions/nightly-2026-12-25-0342a42/.local/horizon-client/26.4.1/data/minecraft")
BIOMES = {f[:-5]: load(f"{LEVEL}/worldgen/biome/{f}").get("temperature", 0) for f in os.listdir(f"{LEVEL}/worldgen/biome")}
# Tags of NeoForge that this game does not have, written down from its `BiomeTagsProvider`.
C_TAGS = {"#c:is_hot/overworld": ["swamp", "mangrove_swamp", "jungle", "bamboo_jungle", "sparse_jungle", "desert", "eroded_badlands", "savanna", "savanna_plateau", "windswept_savanna", "stony_peaks", "warm_ocean"],
          "#c:is_wet": ["swamp", "mangrove_swamp", "jungle", "bamboo_jungle", "sparse_jungle", "beach", "lush_caves", "dripstone_caves"],
          "#c:is_underground": ["lush_caves", "dripstone_caves", "deep_dark"]}


def biomes(v):
    out = set()
    for b in v if isinstance(v, list) else [v]:
        if b in C_TAGS: out |= set(C_TAGS[b])
        elif b.startswith("#"): out |= biomes(load(f"{LEVEL}/tags/worldgen/biome/{b.split(':')[1]}.json")["values"])
        else: out.add(b.split(":")[1])
    return out


for crop in ("beetroots", "cabbages", "carrots", "onions", "potatoes", "tomatoes"):
    get = lambda kind: load(theirs[f"{NS}/{kind}/patch_wild_{crop}.json" if "worldgen" in kind else f"{NS}/{kind}/wild_{crop}.json"])
    c = get("worldgen/configured_feature")["config"]
    parts = []
    for part, closer in (("floor_feature", 0), ("primary_feature", 2), ("secondary_feature", 0)):
        if part not in c: continue
        spread = lambda n: {"type": "minecraft:trapezoid", "min": -n, "max": n, "plateau": 0}
        wide = spread(c["xz_spread"] - closer)
        f = c[part]
        parts.append({"feature": {"type": "minecraft:simple_block", "to_place": {"id": f["feature"]["config"]["to_place"]["state"]["Name"]}},
                      "placement": [{"type": "minecraft:count", "count": c["tries"]}, {"type": "minecraft:offset", "x": wide, "y": spread(c["y_spread"]), "z": wide}, *f["placement"]]})
    # Grass blocks left the tag minecraft:dirt after 1.21.1; this one holds what it had.
    parts = json.loads(json.dumps(parts).replace('"minecraft:dirt"', '"minecraft:substrate_overworld"'))
    write(f"data/{NS}/worldgen/feature/patch_wild_{crop}.json", {"type": "minecraft:overlay", "features": parts})
    p = get("worldgen/placed_feature")
    p["placement"] = [x for x in p["placement"] if x["type"] != f"{NS}:biome_tag"]
    write(f"data/{NS}/worldgen/placed_feature/patch_wild_{crop}.json", p)
    m = get("neoforge/biome_modifier")
    where = [b for b in biomes(m["allowed_biomes"]) - biomes(m.get("denied_biomes", []))
             if m.get("min_temperature", -9) <= BIOMES[b] <= m.get("max_temperature", 9)]
    write(f"data/{NS}/neoforge/biome_modifier/wild_{crop}.json", {"neoforge:conditions": [SWITCH], "type": "neoforge:add_features",
          "biomes": [f"minecraft:{b}" for b in sorted(where)], "features": m["features"], "step": m["step"]})

# Everything of theirs is MIT: all models, pictures, sounds and texts; blockstates only for what is here.
for rel, p in sorted(assets.items()):
    if not rel.startswith(f"{NS}/") or (rel.startswith(f"{NS}/blockstates/") and os.path.basename(rel)[:-5] not in BLOCKS): continue
    os.makedirs(os.path.dirname(f"assets/{rel}"), exist_ok=True)
    shutil.copyfile(p, f"assets/{rel}")
shown = [n for n in order if f"{NS}:{n}" in HAVE]
for n in shown:
    if f"{NS}/models/item/{n}.json" not in assets: print("no item model:", n)
    write(f"assets/{NS}/items/{n}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{n}"}})
write(f"data/physblock/horizon/creative_tab/{NS}.json", {"title": "Farmer's Delight", "icon": f"{NS}:stove", "items": [f"{NS}:{n}" for n in shown]})
print(len(BLOCKS), "blocks,", len(items), "items,", len(foods), "foods,", len(recipes), "recipes,", len(skipped), "left out")
print("not here yet:", ", ".join(left_out))
