#!/usr/bin/env python3
"""Check the Gearbox rehearsal against original Create source and passive binary inputs."""
import argparse
import json
import pathlib
import struct
import subprocess
import zipfile

from trace_ponder_source import CENSUS, ROOT, Schedule, sha, template_structure

METHOD = "KineticsScenes::gearbox"
TEMPLATE = "assets/create/ponder/gearbox.nbt"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=pathlib.Path)
    p.add_argument("binary", type=pathlib.Path)
    a = p.parse_args()
    pin = json.loads(CENSUS.read_text())
    assert sha(a.sources) == pin["sha256_create_source"]
    assert sha(a.binary) == pin["sha256_create_binary"]
    raw = subprocess.run(["java", str(ROOT / "tools/PonderSourceIr.java"), str(a.sources), METHOD],
                         capture_output=True, check=True, timeout=60).stdout
    path = Schedule(json.loads(raw)[METHOD]).run()
    assert (len(path.events), path.clock, path.block) == (31, 360, None)
    group = lambda op: [ev for ev in path.events if ev["op"] == op]
    vals = lambda ev: ev["chain"][-1]["constants"]
    assert vals(group("configureBasePlate")[0]) == [1, 1, 5]
    assert vals(group("setSceneOffsetY")[0]) == [-1]
    assert [ev["tick"] for ev in group("world.hideSection")] == [110, 335, 335]
    assert [ev["tick"] for ev in group("world.setBlock")] == [130] * 4 + [240, 240, 335]
    assert [ev["tick"] for ev in group("effects.rotationDirectionIndicator")] == [250, 250, 345, 345]
    assert [ev["tick"] for ev in group("overlay.showText")] == [30, 150, 265, 360]
    assert any(node["call"] == "attachKeyFrame" for node in group("overlay.showText")[1]["chain"])
    with zipfile.ZipFile(a.binary) as jar:
        t = template_structure(jar.read(TEMPLATE))
        assert (t["size"], len(t["blocks"])) == ([6, 3, 7], 37)
        cells = {tuple(b["pos"]): (t["palette"][b["state"]], b.get("nbt", {})) for b in t["blocks"]}
        for y, part in enumerate(("start", "middle", "end")):
            s, nbt = cells[(3, y, 6)]
            assert s["Name"] == "create:belt"
            assert s["Properties"] == {
                "casing": "false", "part": part, "facing": "east", "slope": "vertical",
            }
            assert (nbt["Speed"], nbt["Casing"]) == (-32.0, "NONE")
        def xyz(tag):
            return [tag[k] for k in ("X", "Y", "Z")]
        belt_controller = xyz(cells[(3, 0, 6)][1]["Controller"])
        origin = [n-p for n, p in zip(belt_controller, (3, 0, 6))]
        local_source = [n-o for n, o in zip(xyz(cells[(3, 2, 3)][1]["Source"]), origin)]
        assert local_source == [3, 2, 4]
        assert [cells[k][1]["Speed"] for k in [(1, 2, 3),(5, 2, 3),(3, 2, 1),(3, 2, 5)]] == [-32., 32., 32., -32.]
        png = jar.read("assets/create/textures/block/belt_scroll.png")
        assert struct.unpack(">II", png[16:24]) == (16, 32)
        translation = json.loads(jar.read("assets/create/lang/en_us.json"))
        # Direct text node of each chain supplies a stock localized line.
        for i, cue in enumerate(group("overlay.showText"), 1):
            text = next(e["constants"][0] for e in cue["chain"] if e["call"] == "text")
            assert translation[f"create.ponder.gearbox.text_{i}"] == text
    print("original gearbox: 31 calls / 360 idle ticks, 37 exact cells, four signed ports, vertical belt and complete 16×32 source sheet")


if __name__ == "__main__":
    main()
