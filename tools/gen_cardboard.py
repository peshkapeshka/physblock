#!/usr/bin/env python3
"""Create 6.0.10: AllItems, AllArmorMaterials, BaseArmorItem, CardboardArmorItem.
Generate only native declarations and references to Create's jar models.
"""
import argparse
import json
from equipment_tab import equipment_group
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ARMOR = (("helmet", "head", 11, "head"), ("chestplate", "chest", 16, "chest"),
         ("leggings", "legs", 15, "leg"), ("boots", "feet", 13, "foot"))


def outputs():
    tab = ROOT / "data/physblock/horizon/creative_tab/kinetics.json"
    creative = json.loads(tab.read_text())
    ids = [f"create:cardboard_{piece}" for piece, *_ in ARMOR]
    creative["items"] = equipment_group(creative["items"], ids, "create:netherite_diving_boots", after=True)
    yield tab, creative
    atlas = ROOT / "assets/minecraft/atlases/blocks.json"
    sources = json.loads(atlas.read_text())
    for texture in ("misc/package_blur", "models/armor/cardboard_layer_1", "models/armor/cardboard_layer_2"):
        val = {"type": "minecraft:single", "resource": "create:" + texture}
        if val not in sources["sources"]:
            sources["sources"].append(val)
    yield atlas, sources
    for (piece, slot, durability, tag), item_id in zip(ARMOR, ids):
        item = item_id.split(":")[1]
        mods = [dict(type="minecraft:" + attr, id="minecraft:armor." + piece, amount=amt,
                     operation="add_value", slot=slot) for attr, amt in (("armor", 1.), ("armor_toughness", 0.))]
        yield ROOT / f"data/create/horizon/item/{item}.json", {"template": "minecraft:stick", "max_stack_size": 1,
            "components": {"minecraft:equippable": {"slot": slot, "equip_sound": "minecraft:item.armor.equip_leather", "asset_id": "create:cardboard"},
                           "minecraft:attribute_modifiers": mods, "minecraft:max_damage": 4*durability,
                           "minecraft:damage": 0, "minecraft:enchantable": {"value": 4},
                           "minecraft:repairable": {"items": "create:cardboard"},
                           "minecraft:cooking_fuel": {"burn_time": 1000, "speed_multiplier": 1.0}}}
        # Vanilla 26.3 selects inventory models by the trim material component.
        cases = [{"when": "minecraft:" + trim, "model": {"type": "minecraft:model", "model": f"create:item/{item}_{trim}_trim"}}
                 for trim in ("quartz", "iron", "netherite", "redstone", "copper", "gold", "emerald", "diamond", "lapis", "amethyst")]
        yield ROOT / f"assets/create/items/{item}.json", {"model": {"type": "minecraft:select", "property": "minecraft:trim_material", "cases": cases, "fallback": {"type": "minecraft:model", "model": f"create:item/{item}"}}}
        path = ROOT / f"data/minecraft/tags/item/{tag}_armor.json"
        obj = json.loads(path.read_text()) if path.exists() else {"replace": False, "values": []}
        if item_id not in obj["values"]:
            obj["values"].append(item_id)
        yield path, obj


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    check = parser.parse_args().check
    missing = []
    for path, data in outputs():
        text = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
        if path.exists() and path.read_text() == text:
            continue
        if check:
            missing.append(str(path.relative_to(ROOT)))
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
    if missing:
        raise SystemExit("Out of date: " + ", ".join(missing))
