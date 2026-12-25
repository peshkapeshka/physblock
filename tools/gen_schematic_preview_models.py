#!/usr/bin/env python3
"""Build a bounded index of original model references, not copied game assets."""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "src/schematic_preview_models.rs"
INPUT_SHA256 = {
    "minecraft": "4508d006323f24fa02876310c192d739af56516eb259000ac50f0909a68c9a2d",
    "create": "192c7b0be13f523dcec9a7a2393bbc2614c3c9bd3edb1f7720a97bcd4f0b87a7",
}
COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
TIMBER = "oak spruce birch jungle acacia dark_oak mangrove cherry pale_oak crimson warped bamboo".split()
BUILDING = "stone cobblestone mossy_cobblestone stone_bricks mossy_stone_bricks bricks granite diorite andesite polished_granite polished_diorite polished_andesite deepslate_bricks deepslate_tiles".split()
# Explicit because bakes and public ModelRefs cannot see runtime connection,
# CTM, fluid layers, biome tint, instant animations or BE geometry.
STATIC_IDS = {
    "minecraft": sorted(set(
        "dirt coarse_dirt rooted_dirt gravel sand red_sand calcite tuff deepslate smooth_stone amethyst_block copper_block iron_block gold_block quartz_block quartz_pillar obsidian netherrack end_stone crafting_table".split()
        + [n + s for n in TIMBER for s in ("_planks", "_slab")]
        + [n + "_log" for n in TIMBER if n not in ("bamboo", "crimson", "warped")]
        + ["stripped_" + n + "_log" for n in TIMBER if n not in ("bamboo", "crimson", "warped")]
        + BUILDING
        + [n + s for n in ("stone", "cobblestone", "mossy_cobblestone", "stone_brick",
                            "mossy_stone_brick", "brick", "granite", "diorite", "andesite",
                            "polished_granite", "polished_diorite", "polished_andesite",
                            "deepslate_brick", "deepslate_tile") for s in ("_slab",)]
        + [n + "_stairs" for n in ("oak", "spruce", "bamboo", "stone_brick", "cobblestone", "andesite", "brick")]
        + [color + s for color in COLORS for s in ("_wool", "_concrete", "_terracotta")]
    )),
    "create": sorted("zinc_block raw_zinc_block zinc_ore deepslate_zinc_ore brass_block andesite_alloy_block cardboard_block bound_cardboard_block andesite_ladder brass_ladder copper_ladder".split()),
}
MAX_MODELS = 512


def rotation(entry, axis):
    value = entry.get(axis, 0)
    if not isinstance(value, int) or value % 90:
        raise ValueError("non-quarter-turn")
    return (value // 90) % 4


def selector(raw):
    return tuple(sorted(tuple(p.split("=", 1)) for p in raw.split(",") if p))


def choices(entry):
    values = entry if isinstance(entry, list) else [entry]
    if not values or len(values) > 16:
        raise ValueError("invalid finite weighted model set")
    rows = []
    for v in values:
        if set(v) - {"model", "x", "y", "z", "uvlock", "weight"}:
            raise ValueError(f"unknown variant flags {v}")
        model = v["model"]
        if ":" not in model:
            model = "minecraft:" + model
        turns = tuple(rotation(v, axis) for axis in "xyz")
        weight = v.get("weight", 1)
        if not isinstance(weight, int) or not 1 <= weight <= 128:
            raise ValueError("model weight outside proven scope")
        rows.append(((model, turns, bool(v.get("uvlock"))), weight))
    return rows


def bake(archives):
    blocks = {}
    inventory = {}
    models = set()
    for ns, path in archives.items():
        if hashlib.sha256(path.read_bytes()).hexdigest() != INPUT_SHA256[ns]:
            raise ValueError(f"unexpected assets for {ns}: {path}")
        with zipfile.ZipFile(path) as z:
            for id in STATIC_IDS[ns]:
                location = f"assets/{ns}/blockstates/{id}.json"
                try:
                    blockstate = json.loads(z.read(location))
                except KeyError:
                    raise ValueError(f"unverified blockstate: {location}") from None
                if set(blockstate) - {"variants"}:
                    raise ValueError(f"multipart or custom definition: {location}")
                variants = [(selector(k), choices(v)) for k, v in blockstate["variants"].items()]
                if not variants:
                    raise ValueError(f"model-less blockstate: {location}")
                for chosen, (k, choice) in enumerate(variants):
                    a = dict(k)
                    for other, _ in variants[:chosen]:
                        # An overlap would require native recovery priority, not guesswork.
                        if all(a[name] == val for name, val in other if name in a):
                            raise ValueError(f"overlapping variants: {location}")
                    models.update(m for m, _ in choice)
                qualified = f"{ns}:{id}"
                blocks[qualified] = sorted(variants)
                inventory[qualified] = {
                    "variant_selectors": len(variants),
                    "weighted_selectors": sum(len(v) > 1 for _, v in variants),
                    "unique_models": len({m for _, choices in variants for m, _ in choices}),
                }
    if len(models) > MAX_MODELS:
        raise ValueError("standalone model / atlas budget")
    return sorted(models), blocks, inventory


def generate(models, blocks):
    buf = ["// Generated 26.3 / Create 6.0.10-280 references; tools/gen_schematic_preview_models.py.",
           "// Models/textures are loaded by Horizon from their own resources; no asset geometry copied.",
           "pub(super) static MODELS: &[(&str, [u8; 3], bool)] = &["]
    for model, turns, uv in models:
        buf.append(f"    ({json.dumps(model)}, {list(turns)}, {str(uv).lower()}),")
    buf += ["];","pub(super) static BLOCKS: &[super::BlockModels] = &["]
    mi = {value: i for i, value in enumerate(models)}
    for name, variants in sorted(blocks.items()):
        buf.append(f"    ({json.dumps(name)}, &[")
        for selector, entries in variants:
            pairs = ", ".join(f"({json.dumps(k)}, {json.dumps(v)})" for k, v in selector)
            choices = ", ".join(f"({mi[m]}, {weight})" for m, weight in entries)
            buf.append(f"        (&[{pairs}], &[{choices}]),")
        buf.append("    ]),")
    buf += ["];",""]
    return "\n".join(buf)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--minecraft", type=Path, required=True, help="pinned vanilla client.jar")
    p.add_argument("--create", type=Path, required=True, help="original Create 6.0.10-280")
    p.add_argument("--check", action="store_true")
    p.add_argument("--coverage", action="store_true", help="print per-block metrics as JSON")
    a = p.parse_args()
    models, blocks, inventory = bake({"minecraft": a.minecraft, "create": a.create})
    expected = generate(models, blocks)
    if a.check:
        if not OUTPUT.is_file() or OUTPUT.read_text() != expected:
            raise SystemExit("Schematic preview model reference index not current")
    else:
        OUTPUT.write_text(expected)
    if a.coverage:
        print(json.dumps({
            "assets_sha256": INPUT_SHA256,
            "total_static_block_ids": len(blocks), "total_standalone_forms": len(models),
            "block_ids": inventory,
        }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
