#!/usr/bin/env python3
"""Read-only extraction of the original gauge helper with its explicit speed=true argument."""
import argparse
import json
import pathlib
import subprocess
import zipfile
from trace_ponder_source import CENSUS, ROOT, Env, Schedule, kind, sha, template_structure


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=pathlib.Path)
    p.add_argument("binary", type=pathlib.Path)
    a = p.parse_args()
    pin = json.loads(CENSUS.read_text())
    assert sha(a.sources) == pin["sha256_create_source"]
    assert sha(a.binary) == pin["sha256_create_binary"]
    wrapper, helper = "KineticsScenes::speedometer", "KineticsScenes::gauge"
    raw = subprocess.run(["java", str(ROOT / "tools/PonderSourceIr.java"), str(a.sources),
                          wrapper, helper], check=True, timeout=60, capture_output=True).stdout
    j = json.loads(raw)
    call = j[wrapper]["body"]["body"][0]["expr"]
    assert kind(call) == "METHOD_INVOCATION" and call["callee"]["name"] == "gauge"
    assert call["args"][-1]["value"] is True
    s = Schedule(j[helper])
    env = Env()
    env.values["speed"] = True
    s.walk(j[helper]["body"], env)
    group = lambda op: [e["tick"] for e in s.events if e["op"] == op]
    assert s.clock == 431
    assert group("world.showSection") == [0, 7, 9, 11, 13, 15, 17, 19, 271]
    assert group("world.setBlock") == [29]
    assert group("overlay.showText") == [39, 171, 301]
    assert group("overlay.showControls") == [164]
    assert group("world.multiplyKineticSpeed") == [129]
    assert group("effects.rotationSpeedIndicator") == [129]
    assert group("world.toggleRedstonePower") == [281]
    with zipfile.ZipFile(a.binary) as z:
        t = template_structure(z.read("assets/create/ponder/gauges.nbt"))
        assert (t["size"], len(t["blocks"])) == ([7, 2, 6], 37)
        p = {tuple(n["pos"]): n for n in t["blocks"]}
        assert [p[(x,1,3)]["nbt"]["Speed"] for x in range(7)] == [32.] * 7
        assert [p[c]["nbt"]["Speed"] for c in [(6,0,2),(0,0,4),(1,0,5)]] == [-16.] * 3
    print("original speedometer helper(true): 431 ticks, 37 exact cells, 32→128 & original comparator at 281")
