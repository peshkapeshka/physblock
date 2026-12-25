#!/usr/bin/env python3
"""Данные баллонов и водолазного снаряжения Create 6.0.10 (MIT).

Перенесено из `AllBlocks` (COPPER_BACKTANK, NETHERITE_BACKTANK), `AllItems` (баллоны, шлемы,
ботинки), `AllArmorMaterials.COPPER`, `BuilderTransformers.backtank`, `AllShapes.BACKTANK`,
`AllEnchantments` (capacity, из datagen Create) и тегов датагена (`pressurized_air_sources`,
`chest_armor`, `head_armor`, `foot_armor`, `c:enchantables`). Ассеты (модели, текстуры)
берутся из jar Create, здесь только ссылки на них.

Запуск: python3 tools/gen_diving.py
"""
import argparse
import json
from equipment_tab import equipment_group
from pathlib import Path

P = Path(__file__).resolve().parents[1]
CHECK = False
STALE = []


def write(rel, data):
    path = P / rel
    expected = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    if path.is_file() and path.read_text() == expected:
        return
    if CHECK:
        STALE.append(rel)
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(expected)


def add_to_tag(rel, values):
    path = P / rel
    data = json.loads(path.read_text()) if path.exists() else {"replace": False, "values": []}
    for v in values:
        if v not in data["values"]:
            data["values"].append(v)
    write(rel, data)


# `ArmorItem.Type` 1.21.1: HELMET, CHESTPLATE, LEGGINGS, BOOTS, BODY. Create передаёт массив
# защиты по порядковому номеру типа, поэтому у меди шлем 2, нагрудник 4, ботинки 1.
COPPER = {"head": 2, "chest": 4, "feet": 1, "toughness": 0.0, "knockback": 0.0, "enchant": 7,
          "repair": "minecraft:copper_ingot", "sound": "create:copper_armor_equip",
          "asset": "create:copper_diving"}
# `ArmorMaterials.NETHERITE`.
NETHERITE = {"head": 3, "chest": 8, "feet": 3, "toughness": 3.0, "knockback": 0.1, "enchant": 15,
             "repair": "minecraft:netherite_ingot", "sound": "minecraft:item.armor.equip_netherite",
             "asset": "create:netherite_diving"}
TYPE_NAME = {"head": "helmet", "chest": "chestplate", "feet": "boots"}
# `ArmorItem.Type.getDurability(m)`: 11/16/15/13 × m.
DURABILITY_BASE = {"head": 11, "chest": 16, "feet": 13}


def armor_modifiers(mat, slot):
    """`ArmorMaterial`/`ArmorItem.createAttributes`: броня, прочность и (если > 0) стойкость."""
    rid = f"minecraft:armor.{TYPE_NAME[slot]}"
    mods = [
        {"type": "minecraft:armor", "amount": float(mat[slot]), "id": rid, "operation": "add_value", "slot": slot},
        {"type": "minecraft:armor_toughness", "amount": mat["toughness"], "id": rid, "operation": "add_value", "slot": slot},
    ]
    if mat["knockback"] > 0:
        mods.append({"type": "minecraft:knockback_resistance", "amount": mat["knockback"], "id": rid,
                     "operation": "add_value", "slot": slot})
    return mods


def armor_item(mat, slot, durability_mul=None, block=None, fire=False):
    comps = {
        # `asset_id` нужен, чтобы `CustomHeadLayer` не рисовал шлем предметом на голове. Ванильный
        # слой брони Horizon рисует только предметы `minecraft:`, костюм рисует мод
        # (`diving::SuitLayer`, текстуры `create:textures/models/armor/*` из jar).
        "minecraft:equippable": {"slot": slot, "equip_sound": mat["sound"], "asset_id": mat["asset"]},
        "minecraft:attribute_modifiers": armor_modifiers(mat, slot),
        "minecraft:enchantable": {"value": mat["enchant"]},
        "minecraft:repairable": {"items": mat["repair"]},
        "!minecraft:cooking_fuel": {},
    }
    if durability_mul is not None:
        comps["minecraft:max_damage"] = DURABILITY_BASE[slot] * durability_mul
        comps["minecraft:damage"] = 0
    if fire:
        comps["minecraft:damage_resistant"] = {"types": "#minecraft:is_fire"}
    data = {"template": "minecraft:stick", "max_stack_size": 1, "components": comps}
    if block:
        # `BacktankItem.useOn` → `BacktankBlockItem.useOn`: по блоку ставит баллон.
        data["block"] = block
    return data


def backtank_block(netherite):
    # `SharedProperties.copperMetal` / `netheriteMetal`: свойства медного / незеритового блока.
    props = {
        "hardness": 50.0 if netherite else 3.0,
        "explosion_resistance": 1200.0 if netherite else 6.0,
        "occludes": False,
        "requires_tool": True,
        "sounds": "minecraft:netherite_block" if netherite else "minecraft:copper_block",
        # MapColor.COLOR_BLACK = 29, COLOR_ORANGE = 15.
        "map_color": 29 if netherite else 15,
    }
    # `AllShapes.BACKTANK`: (3,0,3)-(13,12,13) и шестивоксельный столб по Y (5,0,5)-(11,16,11).
    shape = [[3 / 16, 0, 3 / 16, 13 / 16, 12 / 16, 13 / 16], [5 / 16, 0, 5 / 16, 11 / 16, 1, 11 / 16]]
    name = "netherite_backtank" if netherite else "copper_backtank"
    return {
        "template": "minecraft:heavy_core",
        "properties": props,
        "state_properties": {"facing": {"type": "enum", "values": ["north", "south", "west", "east"]}},
        "default_state": {"facing": "north", "waterlogged": "false"},
        "shapes": {"default": shape},
        "item": False,
        "pick_item": f"create:{name}",
    }


def main():
    for netherite in (False, True):
        mat = NETHERITE if netherite else COPPER
        metal = "netherite" if netherite else "copper"
        tank = f"{metal}_backtank"
        write(f"data/create/horizon/block/{tank}.json", backtank_block(netherite))
        # Баллон без прочности (`BacktankItem` не задаёт `durability`).
        write(f"data/create/horizon/item/{tank}.json", armor_item(mat, "chest", block=f"create:{tank}", fire=netherite))
        mul = 37 if netherite else 7
        write(f"data/create/horizon/item/{metal}_diving_helmet.json", armor_item(mat, "head", mul, fire=netherite))
        write(f"data/create/horizon/item/{metal}_diving_boots.json", armor_item(mat, "feet", mul, fire=netherite))
        for item in (tank, f"{metal}_diving_helmet", f"{metal}_diving_boots"):
            write(f"assets/create/items/{item}.json", {"model": {"type": "minecraft:model", "model": f"create:item/{item}"}})
        # Лут `BuilderTransformers.backtank`: сам баллон; воздух и компоненты блок-сущности
        # переносит мод (`diving::loot`).
        write(f"data/create/loot_table/blocks/{tank}.json", {
            "type": "minecraft:block",
            "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": f"create:{tank}"}],
                       "conditions": [{"condition": "minecraft:survives_explosion"}]}],
        })
    tanks = ["create:copper_backtank", "create:netherite_backtank"]
    add_to_tag("data/minecraft/tags/block/mineable/pickaxe.json", tanks)
    write("data/create/tags/item/pressurized_air_sources.json", {"replace": False, "values": tanks})
    add_to_tag("data/minecraft/tags/item/chest_armor.json", tanks)
    add_to_tag("data/minecraft/tags/item/head_armor.json", ["create:copper_diving_helmet", "create:netherite_diving_helmet"])
    add_to_tag("data/minecraft/tags/item/foot_armor.json", ["create:copper_diving_boots", "create:netherite_diving_boots"])
    add_to_tag("data/c/tags/item/enchantables.json", ["#create:pressurized_air_sources"])
    add_to_tag("data/minecraft/tags/enchantment/in_enchanting_table.json", ["create:capacity"])
    add_to_tag("data/minecraft/tags/enchantment/non_treasure.json", ["create:capacity"])
    # `AllEnchantments.CAPACITY` (datagen Create).
    write("data/create/enchantment/capacity.json", {
        "anvil_cost": 1,
        "description": {"translate": "enchantment.create.capacity"},
        "max_cost": {"base": 45, "per_level_above_first": 15},
        "max_level": 3,
        "min_cost": {"base": 15, "per_level_above_first": 15},
        "slots": ["mainhand"],
        "supported_items": "#create:pressurized_air_sources",
        "weight": 10,
    })
    # Вкладка: порядок `AllItems` — баллоны, шлемы, ботинки перед наждачной бумагой.
    tab_path = P / "data/physblock/horizon/creative_tab/kinetics.json"
    tab = json.loads(tab_path.read_text())
    order = ["create:copper_backtank", "create:netherite_backtank", "create:copper_diving_helmet",
             "create:netherite_diving_helmet", "create:copper_diving_boots", "create:netherite_diving_boots"]
    tab["items"] = equipment_group(tab["items"], order, "create:sand_paper")
    write("data/physblock/horizon/creative_tab/kinetics.json", tab)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    CHECK = parser.parse_args().check
    main()
    if STALE:
        raise SystemExit("Out of date: " + ", ".join(STALE))
