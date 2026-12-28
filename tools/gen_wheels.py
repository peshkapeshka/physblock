"""Water wheel models in every vanilla wood (`WaterWheelRenderer.generateModel`)."""
import json, pathlib

OUT = pathlib.Path(__file__).parent.parent / "assets/physblock/models/block/water_wheel"
KINDS = {
    "small": ("water_wheel", "water_wheel"),
    "large": ("large_water_wheel", "waterwheel_large"),
    "extension": ("large_water_wheel", "waterwheel_large_extension"),
}
LOGS = {"bamboo": "bamboo_block", "crimson": "crimson_stem", "warped": "warped_stem"}

OUT.mkdir(parents=True, exist_ok=True)
for wood in "spruce oak birch jungle acacia dark_oak mangrove cherry pale_oak bamboo crimson warped".split():
    log = LOGS.get(wood, f"{wood}_log")
    for kind, (folder, obj) in KINDS.items():
        textures = {"planks": f"minecraft:block/{wood}_planks", "log": f"minecraft:block/{log}"}
        if kind != "small":
            textures["log_top"] = f"minecraft:block/{log}_top"
        (OUT / f"{wood}_{kind}.json").write_text(json.dumps({
            "parent": f"create:block/{folder}/textures",
            "loader": "neoforge:obj",
            "flip_v": True,
            "model": f"create:models/block/{folder}/{obj}.obj",
            "textures": textures,
        }, indent=2) + "\n", encoding="utf8")
