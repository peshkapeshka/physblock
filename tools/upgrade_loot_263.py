#!/usr/bin/env python3
"""Таблицы добычи 1.21.1 → форма 26.3, как их читает Horizon 7ec3f5b.

Порт правил `upgrade_loot` / `upgrade_condition` / `type_number` из
`crates/horizon-port-pack/src/carry.rs` (Horizon 7ec3f5b): список `conditions`
становится одним `condition` (`minecraft:all_of` для нескольких), `functions` —
`modifier`, у условий и функций вид в `type`, голый `{min, max}` получает
`minecraft:uniform`. Оценщик добычи блоков Horizon читает у условия только `type`:
условие со старым ключом `condition` всегда ложно, и пул не выпадает.

Без аргументов — проверка (код 1, если есть что менять). С `--write` — правка на месте.
Можно передать JSON-файл вместо дерева data/: тогда печатается результат.
"""
import json
import pathlib
import sys

LOOT_CONDITIONS = {
    "all_of", "any_of", "damage_source_properties", "enchantment_active_check",
    "entity_properties", "entity_scores", "environment_attribute_check",
    "float_value_check", "int_value_check", "inverted", "killed_by_player",
    "location_check", "match_block", "match_tool", "random_chance",
    "random_chance_with_enchanted_bonus", "survives_explosion", "table_bonus",
    "time_check", "weather_check", "block_state_property", "value_check", "reference",
}


def rename_kind(v, key):
    if isinstance(v, dict) and "type" not in v and key in v:
        kind = v.pop(key)
        v["type"] = kind


def type_number(v):
    if not isinstance(v, dict):
        return
    if "type" not in v and "min" in v and "max" in v:
        v["type"] = "minecraft:uniform"
    kind = str(v.get("type", "")).removeprefix("minecraft:")
    for key in {"uniform": ("min", "max"), "binomial": ("n", "p")}.get(kind, ()):
        if key in v:
            type_number(v[key])


def type_function_numbers(f):
    kind = str(f.get("type", "")).removeprefix("minecraft:")
    key = {
        "set_count": "count", "enchanted_count_increase": "count",
        "set_damage": "damage", "enchant_with_levels": "levels",
        "set_ominous_bottle_amplifier": "amplifier",
    }.get(kind)
    if key and key in f:
        type_number(f[key])
    if kind == "limit_count" and isinstance(f.get("limit"), dict):
        for k in ("min", "max"):
            if k in f["limit"]:
                type_number(f["limit"][k])


def named_tool_condition(predicate):
    if not isinstance(predicate, dict):
        return None
    keys = list(predicate)
    if keys == ["items"]:
        items = predicate["items"]
        if items == "minecraft:shears" or items == ["minecraft:shears"]:
            return "minecraft:tool/can_shear"
    if keys == ["predicates"]:
        preds = predicate["predicates"]
        ench = preds.get("minecraft:enchantments") if isinstance(preds, dict) else None
        if isinstance(ench, list) and len(ench) == 1 and len(preds) == 1:
            e = ench[0]
            levels = e.get("levels", {})
            if (e.get("enchantments") == "minecraft:silk_touch"
                    and levels.get("min", 1) <= 1 and "max" not in levels):
                return "minecraft:tool/can_silk_touch"
    return None


def upgrade_condition(c):
    if not isinstance(c, dict):
        return c
    rename_kind(c, "condition")
    kind = c.get("type")
    if isinstance(kind, str) and ":" not in kind:
        c["type"] = kind = "minecraft:" + kind
    if kind == "minecraft:reference" and isinstance(c.get("name"), str):
        return c["name"]
    if "term" in c:
        c["term"] = upgrade_condition(c["term"])
    if isinstance(c.get("terms"), list):
        c["terms"] = [upgrade_condition(t) for t in c["terms"]]
    if kind == "minecraft:match_tool":
        named = named_tool_condition(c.get("predicate"))
        if named:
            return named
    return c


def upgrade_loot(v):
    if isinstance(v, list):
        for i, x in enumerate(v):
            v[i] = upgrade_loot(x)
        return v
    if not isinstance(v, dict):
        return v
    if v.get("type") == "minecraft:loot_table" and v.get("value") == "minecraft:empty":
        v.pop("value")
        v["type"] = "minecraft:empty"
    if isinstance(v.get("pools"), list):
        for pool in v["pools"]:
            for key in ("rolls", "bonus_rolls"):
                if isinstance(pool, dict) and key in pool:
                    type_number(pool[key])
    if isinstance(v.get("conditions"), list):
        conds = [upgrade_condition(c) for c in v.pop("conditions")]
        v["condition"] = conds[0] if len(conds) == 1 else {"type": "minecraft:all_of", "terms": conds}
    elif isinstance(v.get("condition"), dict) and "condition" in v["condition"]:
        # Одиночное условие, уже под новым ключом, но со старым видом внутри.
        v["condition"] = upgrade_condition(v["condition"])
    if isinstance(v.get("functions"), list):
        fs = v.pop("functions")
        for f in fs:
            rename_kind(f, "function")
            type_function_numbers(f)
            upgrade_loot(f)
        v["modifier"] = fs
    for k in list(v):
        if k not in ("condition", "modifier"):
            v[k] = upgrade_loot(v[k])
    return v


def main(argv):
    write = "--write" in argv
    args = [a for a in argv if not a.startswith("--")]
    if args and pathlib.Path(args[0]).is_file():
        print(json.dumps(upgrade_loot(json.load(open(args[0]))), indent=2))
        return 0
    root = pathlib.Path(args[0] if args else pathlib.Path(__file__).resolve().parent.parent / "data")
    changed = []
    for p in sorted(root.glob("*/loot_table/**/*.json")):
        before = json.loads(p.read_text())
        after = upgrade_loot(json.loads(p.read_text()))
        if after != before:
            changed.append(p)
            if write:
                p.write_text(json.dumps(after, indent=2) + "\n")
    for p in changed:
        print(("upgraded " if write else "old shape ") + str(p.relative_to(root)))
    print(f"{len(changed)} file(s)", file=sys.stderr)
    return 1 if changed and not write else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
