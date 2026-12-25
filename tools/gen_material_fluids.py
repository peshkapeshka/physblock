#!/usr/bin/env python3
"""Create 6.0.10: native food fluids, tags and default zinc vein placement.

Uses only recipe/worldgen data and references to the original jar's sprites.
No crafting, furnace, assets or village injection.
"""
import argparse
import json
import sys
from pathlib import Path
from zipfile import ZipFile

sys.dont_write_bytecode = True
from gen_materials import DEFAULT_JAR, ROOT


def files(jar):
    data = lambda p: json.loads(jar.read(p))
    for name in ("honey", "chocolate", "tea", "milk"):
        decl = {"sprite": f"create:fluid/{name}_still"}
        assert f"assets/create/textures/fluid/{name}_still.png" in jar.namelist()
        if name in ("honey", "chocolate"):
            assert f"assets/create/textures/fluid/{name}_flow.png" in jar.namelist()
            decl["world"] = {
                "tick_delay": 25, "drop_off": 2, "slope_find_distance": 3,
                "source_conversion": False, "bucket": True,
            }
            yield f"assets/create/items/{name}_bucket.json", {
                "model": {"type": "minecraft:model", "model": f"create:item/{name}_bucket"}}
        yield f"data/create/horizon/fluid/{name}.json", decl
    for name in ("honey", "chocolate", "tea"):
        path = f"data/c/tags/fluid/{name}.json"
        payload = data(path)
        if name == "tea":
            # Horizon tank-only fluids have no physical/flowing variant.
            payload["values"].remove("create:flowing_tea")
        yield path, payload
    # NeoForge adds Minecraft milk to c:milk. Use it when another package
    # supplies it; otherwise expose the actual vanilla milk bucket as our
    # tank-only counterpart without claiming the whole minecraft namespace.
    yield "data/c/tags/fluid/milk.json", {"values": [
        {"id": "minecraft:milk", "required": False},
        {"id": "minecraft:flowing_milk", "required": False},
        "create:milk",
    ]}
    for name in ("honey", "chocolate"):
        p = f"data/c/tags/item/buckets/{name}.json"
        yield p, data(p)
    for p in (
        "data/create/worldgen/configured_feature/zinc_ore.json",
        "data/create/worldgen/placed_feature/zinc_ore.json",
        "data/create/neoforge/biome_modifier/zinc_ore.json",
    ):
        d = data(p)
        if "/placed_feature/" in p:
            tracked_config = {"type": "create:config_filter"}
            assert d["placement"][-1] == tracked_config
            # That type only tests Create's disableWorldGen; the pinned
            # Horizon SDK has no custom PlacementModifier, default is enabled.
            d["placement"].pop()
        yield p, d

    atlas = "assets/minecraft/atlases/blocks.json"
    d = json.loads((ROOT / atlas).read_text())
    expected = [f"create:fluid/{n}_{v}" for n in ("honey", "chocolate", "tea", "milk")
                for v in (("still", "flow") if n in ("honey", "chocolate") else ("still",))]
    present = {s.get("resource") for s in d["sources"]}
    d["sources"].extend({"type": "minecraft:single", "resource": s} for s in expected if s not in present)
    yield atlas, d
    tab = "data/physblock/horizon/creative_tab/kinetics.json"
    d = json.loads((ROOT / tab).read_text())
    for n in ("honey", "chocolate"):
        value = f"create:{n}_bucket"
        if value not in d["items"]:
            d["items"].append(value)
    yield tab, d


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jar", nargs="?", type=Path, default=DEFAULT_JAR)
    parser.add_argument("--check", action="store_true")
    a = parser.parse_args()
    changed = []
    with ZipFile(a.jar) as jar:
        for name, d in files(jar):
            path = ROOT / name
            text = json.dumps(d, indent=2, ensure_ascii=False) + "\n"
            if path.is_file() and path.read_text() == text:
                continue
            if a.check:
                changed.append(name)
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
    if changed:
        parser.exit(1, "Out of date:\n" + "\n".join(changed) + "\n")
