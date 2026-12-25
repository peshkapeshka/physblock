#!/usr/bin/env python3
"""Cross-check the hand-authored large-cog projection against both pinned JARs."""
import argparse
import json
import pathlib
import subprocess
import zipfile

from trace_ponder_source import CENSUS, ROOT, Schedule, sha, template_structure

METHOD = "KineticsScenes::largeCogAsRelay"
TIMELINE = [
    (0, "title"), (0, "configureBasePlate"), (0, "world.setBlock"), (0, "showBasePlate"),
    (5, "world.showSection"), (10, "world.showSection"),
    (15, "world.showSection"), (15, "world.showSection"),
    (20, "world.showSection"), (25, "world.showSection"), (25, "overlay.showText"),
    (95, "world.hideSection"),
    (110, "world.modifyBlock"), (110, "world.setKineticSpeed"), (110, "world.showSection"),
    (115, "world.showSection"), (115, "world.showSection"),
    (120, "world.showSection"), (125, "world.showSection"),
    (130, "overlay.showText"), (130, "effects.rotationSpeedIndicator"),
    (130, "effects.rotationSpeedIndicator"),
]


def member(n, owner, key):
    return n["kind"] == "MEMBER_SELECT" and n["member"] == key and n["recv"]["name"] == owner


def literals(n):
    return tuple(a["value"] for a in n["args"])


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("sources", type=pathlib.Path)
    ap.add_argument("binary", type=pathlib.Path)
    args = ap.parse_args()
    pin = json.loads(CENSUS.read_text())
    assert sha(args.sources) == pin["sha256_create_source"]
    assert sha(args.binary) == pin["sha256_create_binary"]
    raw = subprocess.run(["java", str(ROOT / "tools/PonderSourceIr.java"),
                          str(args.sources), METHOD], capture_output=True,
                         check=True, timeout=60).stdout
    trace = Schedule(json.loads(raw)[METHOD]).run()
    assert (trace.block, trace.clock) == (None, 190)
    assert [(e["tick"], e["op"]) for e in trace.events] == TIMELINE
    e = trace.events
    assert e[1]["chain"][-1]["constants"] == [1, 1, 5]
    assert e[2]["chain"][-1]["constants"][-1] is False
    mutation = e[2]["chain"][-1]["arguments"]
    assert literals(mutation[0]) == (4, 2, 3)
    assert member(mutation[1]["args"][-1], "Axis", "X")
    hidden = e[11]["chain"][-1]["arguments"]
    assert literals(hidden[0]) == (3, 2, 1, 3, 2, 5)
    assert member(hidden[1], "Direction", "SOUTH")
    center_change = e[12]["chain"][-1]["arguments"]
    assert literals(center_change[0]) == (3, 2, 3)
    assert member(center_change[1]["body"]["args"][-1], "Axis", "X")
    assert e[13]["chain"][-1]["constants"][-1] == 16
    assert literals(e[13]["chain"][-1]["arguments"][0]) == (1, 2, 3, 5, 2, 3)
    assert [literals(m["chain"][-1]["arguments"][0]) for m in e[-2:]] == [(3, 1, 3), (4, 2, 3)]
    with zipfile.ZipFile(args.binary) as jar:
        original = json.loads(jar.read("assets/create/particles/rotation_indicator.json"))
        projected = json.loads((ROOT / "assets/physblock/particles/ponder_rotation_indicator.json").read_text())
        assert projected["textures"] == original["textures"]
        locale = json.loads(jar.read("assets/create/lang/en_us.json"))
        for event, key in zip([0, 10, 19], ["header", "text_1", "text_2"]):
            assert e[event]["chain"][0 if event == 0 else 2]["constants"][-1] == locale[
                f"create.ponder.large_cogwheel.{key}"]
        t = template_structure(jar.read("assets/create/ponder/cog/large.nbt"))
        assert (t["size"], len(t["blocks"])) == ([6, 3, 6], 35)
        cells = {tuple(b["pos"]): (t["palette"][b["state"]], b.get("nbt", {})) for b in t["blocks"]}
        for x, y, z in [(3, 0, 3), (3, 1, 3), *((3, 2, i) for i in range(1, 6))]:
            assert cells[(x, y, z)][1]["Speed"] == 16
        for x in [1, 2, 4, 5]:
            assert cells[(x, 2, 3)][1]["Speed"] == 0
        assert {b[0]["Name"] for p,b in cells.items() if p[1] == 2} == {"create:shaft", "create:large_cogwheel"}
    print("original 190-tick delay clock, 22 scheduled calls, 35 cells, 8 original glitter sprites")


if __name__ == "__main__":
    main()
