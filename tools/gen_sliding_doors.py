#!/usr/bin/env python3
"""Horizon declarations: Create 6.0.10 (BuilderTransformers.slidingDoor, AllBlocks,
SlidingDoorShapes, MIT). Only refer to the art in the external jar."""
import itertools
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOORS = {"andesite": (11, "stone", True), "brass": (40, "stone", False),
         "copper": (15, "stone", True), "train": (45, "netherite_block", False),
         "framed_glass": (0, "glass", False)}
FACING = ["east", "south", "west", "north"]


def write(name, data):
    p = ROOT / name
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")


def bounds(face, right, moving, folding):
    # Bottom is at y=0 with the east-facing door at x=0..3.
    if moving:
        xmin, zmin, xmax, zmax = ((0, 13, 9, 19) if right else (0, -3, 9, 3)) if folding else (
            (0, 13, 3, 29) if right else (0, -13, 3, 3))
    else:
        xmin, zmin, xmax, zmax = 0, 0, 3, 16
    for _ in range(FACING.index(face)):
        xmin, zmin, xmax, zmax = 16 - zmax, xmin, 16 - zmin, xmax
    return [[xmin/16, 0, zmin/16, xmax/16, 1, zmax/16]]


def tag(name, items, field="values"):
    p = ROOT / name
    data = json.loads(p.read_text()) if p.exists() else {"replace": False, field: []}
    for i in items:
        if i not in data[field]:
            data[field].append(i)
    write(name, data)


def main():
    ids = []
    for prefix, (color, sound, folds) in DOORS.items():
        name = prefix + "_door"
        id_ = "create:" + name
        ids.append(id_)
        def enum(v):
            return {"type": "enum", "values": v}
        schema = {"facing": enum(FACING), "half": enum(["lower", "upper"]),
                  "hinge": enum(["left", "right"])}
        schema.update({k: {"type": "boolean"} for k in ["open", "powered", "visible"]})
        init = dict(facing="north", half="lower", hinge="left", open="false", powered="false", visible="true")
        shapes = {}
        for f, h, o, v in itertools.product(FACING, ["left","right"], ["false","true"], ["false","true"]):
            shapes[",".join([f,h,o,v])] = bounds(f, h == "right", o == "true" or v == "false", folds)
        write(f"data/create/horizon/block/{name}.json", {
            "template": "minecraft:glass", "properties": {"hardness": 3.0, "explosion_resistance": 6.0,
            "requires_tool": True, "occludes": False, "map_color": color, "sounds": "minecraft:"+sound,
            "push_reaction": "POPPED"},
            "state_properties": schema, "default_state": init,
            "shapes": {"properties": ["facing","hinge","open","visible"], "values": shapes}})
        # Dynamic geometry is rendered by the lower BE. Only bake the two static door halves.
        variants = {"visible=false": {"model": "minecraft:block/block"}}
        for i, f in enumerate(FACING):
            for half, suffix in [("lower", "bottom"), ("upper", "top")]:
                wrapper = f"physblock:block/sliding_doors/{name}_{suffix}"
                write(f"assets/physblock/models/block/sliding_doors/{name}_{suffix}.json", {
                    "parent": f"create:block/{name}/block_{suffix}", "render_type": "minecraft:cutout_mipped"})
                variants[f"facing={f},half={half},visible=true"] = {
                    "model": wrapper, "y": i*90}
        write(f"assets/create/blockstates/{name}.json", {"variants": variants})
        write(f"assets/create/items/{name}.json", {"model": {"type": "minecraft:model","model": "create:item/"+name}})
        write(f"data/create/loot_table/blocks/{name}.json", {"type": "minecraft:block","pools": [{
            "rolls":1, "conditions": [{"type":"minecraft:survives_explosion"},
            {"type":"minecraft:match_block","blocks":id_,"state":{"half":"lower"}}],
            "entries":[{"type":"minecraft:item","name":id_}]}]})
    for name in ["minecraft/tags/block/mineable/pickaxe", "minecraft/tags/block/doors",
                 "minecraft/tags/block/wooden_doors", "minecraft/tags/item/doors",
                 "create/tags/item/contraption_controlled"]:
        tag("data/"+name+".json",ids)
    tag("data/physblock/horizon/creative_tab/kinetics.json",ids,"items")


if __name__ == "__main__":
    main()
