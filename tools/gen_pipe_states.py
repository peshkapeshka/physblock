#!/usr/bin/env python3
"""Добавляет трубе Create вид соединения `detailed` (AttachmentTypes.DETAILED_CONNECTION: только
rim_connector) и корпус при ветвлении (`FluidPipeBlock.shouldDrawCasing`). Запуск из корня проекта.
Модели — из jar Create (на них только ссылки)."""
import itertools, json

DIRS = ["down", "east", "north", "south", "up", "west"]
VALUES = ["false", "true", "rim", "drain", "detailed"]
OPEN = "true|rim|drain|detailed"

bs_path = "assets/create/blockstates/fluid_pipe.json"
bs = json.load(open(bs_path))
parts = []
for x in bs["multipart"]:
    m = x["apply"].get("model", "") if isinstance(x["apply"], dict) else ""
    if m.endswith("/casing") or "/rim_connector/" in m and False:
        continue
    w = x.get("when", {})
    for k, v in list(w.items()):
        if v in ("true|rim|drain", "true|rim|drain|detailed"):
            w[k] = OPEN
        elif v in ("rim|drain", "rim|drain|detailed") and "/rim_connector/" in m:
            w[k] = "rim|drain|detailed"
    if m.endswith("/casing"):
        continue
    parts.append(x)
# Корпус: в одной плоскости открыто больше двух сторон.
axes = {"x": ["down", "up", "north", "south"], "y": ["north", "south", "east", "west"], "z": ["down", "up", "east", "west"]}
ors = []
for ds in axes.values():
    for trio in itertools.combinations(ds, 3):
        ors.append({d: OPEN for d in trio})
parts.append({"when": {"OR": ors}, "apply": {"model": "create:block/fluid_pipe/casing"}})
bs["multipart"] = parts
json.dump(bs, open(bs_path, "w"), indent=1)

dp = "data/create/horizon/block/fluid_pipe.json"
d = json.load(open(dp))
for k in DIRS:
    d["state_properties"][k]["values"] = VALUES
old = d["shapes"]["values"]
props = d["shapes"]["properties"]
new = {}
for combo in itertools.product(VALUES, repeat=len(props)):
    key = ",".join(combo)
    base = ",".join("true" if v == "detailed" else v for v in combo)
    new[key] = old[base]
d["shapes"]["values"] = new
json.dump(d, open(dp, "w"), separators=(",", ":"))
print("ok", len(parts), len(new))
