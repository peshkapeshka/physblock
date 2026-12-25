#!/usr/bin/env python3
"""Trace both exact authored relay chapters and their local fixture/rotation cells."""
import argparse
import json
import pathlib
import subprocess
import zipfile

from trace_ponder_source import CENSUS, ROOT, Schedule, sha, template_structure


def clock(ast, total):
    s = Schedule(ast).run()
    assert s.clock == total and s.block is None
    return lambda op: [e["tick"] for e in s.events if e["op"] == op]


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=pathlib.Path)
    p.add_argument("binary", type=pathlib.Path)
    a = p.parse_args()
    pin = json.loads(CENSUS.read_text())
    assert sha(a.sources) == pin["sha256_create_source"] and sha(a.binary) == pin["sha256_create_binary"]
    chain, cogs = "ChainDriveScenes::chainDriveAsRelay", "KineticsScenes::cogsSpeedUp"
    raw = subprocess.run(["java", str(ROOT / "tools/PonderSourceIr.java"), str(a.sources), chain, cogs],
                         check=True, capture_output=True, timeout=60).stdout
    ast = json.loads(raw)
    rel = clock(ast[chain], 302)
    cog = clock(ast[cogs], 390)
    assert rel("world.hideSection") == [210]
    assert rel("world.modifyBlock") == [242]
    assert rel("effects.rotationDirectionIndicator") == [140, 140, 292]
    assert rel("overlay.showText") == [70, 160, 302]
    assert cog("world.makeSectionIndependent") == [235]
    assert cog("world.moveSection") == [235, 250] and cog("world.rotateSection") == [240, 250]
    assert cog("world.setBlock") == [15, 15, 250, 250]
    assert cog("world.setKineticSpeed") == [15, 235, 255, 255]
    assert cog("effects.rotationSpeedIndicator") == [125, 265]
    with zipfile.ZipFile(a.binary) as z:
        t = template_structure(z.read("assets/create/ponder/cog/speedup.nbt"))
        assert (t["size"], len(t["blocks"])) == ([6, 3, 5], 39)
        cells = {tuple(b["pos"]): (t["palette"][b["state"]],b.get("nbt",{})) for b in t["blocks"]}
        assert {p for p in cells if p[0]==3 and 1<=p[1]<=2 and 2<=p[2]<=3} == {(3,1,2),(3,2,3)}
        assert cells[(3,1,2)][1]["Speed"] == 32. and cells[(3,2,3)][1]["Speed"] == 0.
        t = template_structure(z.read("assets/create/ponder/chain_drive/relay.nbt"))
        assert (t["size"], len(t["blocks"])) == ([6, 4, 5], 40)
        cells = {tuple(b["pos"]): (t["palette"][b["state"]],b.get("nbt",{})) for b in t["blocks"]}
        for p in [(2,1,0),(2,1,1),(3,3,0)]:
            assert cells[p][1]["Speed"] == 32.
        assert cells[(3,1,0)][0]["Properties"] == {"part":"start","axis":"x","axis_along_first":"false"}
        strings = json.loads(z.read("assets/create/lang/en_us.json"))
        assert all(strings.get(f"create.ponder.shared.rpm{rpm}") for rpm in (8, 16, 32))
    print("Original source inputs: chain 302 ticks/40 cells; cog speedup 390 ticks/39 cells, exact rigid pair and locale keys")
