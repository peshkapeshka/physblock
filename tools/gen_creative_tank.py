#!/usr/bin/env python3
"""Творческий жидкостный бак: модели-наследники моделей бака (gen_tank_models.py) с текстурами
творческого бака из jar Create (`FluidTankGenerator("creative_")`, `FluidTankModel.creative`)
и blockstate с теми же свойствами, что у бака. Запуск из корня проекта."""
import json, os

MAP = {
    "create:block/fluid_tank_connected": "create:block/creative_fluid_tank_connected",
    "create:block/fluid_tank_top_connected": "create:block/creative_casing_connected",
    "create:block/fluid_tank_inner_connected": "create:block/creative_casing_connected",
    "create:block/fluid_tank_window": "create:block/creative_fluid_tank_window",
    "create:block/fluid_tank_window_single": "create:block/creative_fluid_tank_window_single",
    "create:block/fluid_tank": "create:block/creative_fluid_tank",
}

def main():
    src = "assets/physblock/models/block/tank"
    out = "assets/physblock/models/block/creative_tank"
    os.makedirs(out, exist_ok=True)
    for f in sorted(os.listdir(src)):
        m = json.load(open(f"{src}/{f}"))
        tex = {k: MAP.get(v, v) for k, v in m.get("textures", {}).items()}
        json.dump({"parent": f"physblock:block/tank/{f[:-5]}", "textures": tex}, open(f"{out}/{f}", "w"), indent=1)
    bs = json.load(open("assets/create/blockstates/fluid_tank.json"))
    for v in bs["variants"].values():
        v["model"] = v["model"].replace("physblock:block/tank/", "physblock:block/creative_tank/")
    json.dump(bs, open("assets/create/blockstates/creative_fluid_tank.json", "w"), indent=1)

if __name__ == "__main__":
    main()
