#!/usr/bin/env python3
"""Recipes, their advancements and world generation of an added mod load only while its switch is on.

    python -I tools/addon_conditions.py NAMESPACE MOD     (MOD: its `id` in src/addons.rs)

Writes the load condition into data/NAMESPACE; files that have it stay as they are."""
import json, pathlib, sys

namespace, mod = sys.argv[1:]
root = pathlib.Path(__file__).resolve().parent.parent / "data" / namespace
want, n = {"type": "physblock:addon", "mod": mod}, 0
for part in ("recipe", "advancement/recipes", "neoforge/biome_modifier", "neoforge/global_loot_modifiers"):
    for f in sorted((root / part).rglob("*.json")):
        v = json.loads(f.read_text(encoding="utf-8"))
        have = v.get("neoforge:conditions", [])
        if want not in have:
            v = {"neoforge:conditions": [want, *have], **{k: x for k, x in v.items() if k != "neoforge:conditions"}}
            f.write_text(json.dumps(v, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
            n += 1
print(n, "files changed")
