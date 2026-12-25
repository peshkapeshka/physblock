#!/usr/bin/env python3
"""Fail-closed projection of the original, scene-local Analog Lever rehearsal."""
import argparse
import hashlib
import json
import pathlib
import subprocess
import zipfile

from trace_ponder_source import CENSUS, ROOT, Schedule, scalar, kind, sha, template_structure

METHOD = "RedstoneScenes::analogLever"
OUT = ROOT / "src/ponder_analog.generated.rs"
LEVER = (2,2,2)
LAMP = (4,1,0)
ANCHOR = "[2.5, 2.25, 2.5]"


def need(test, message):
    if not test:
        raise ValueError(message)


def val(n, env):
    a = scalar(n, env)
    need(type(a) is int, "unresolved local integer")
    return a


def position(n, env, wires):
    k = kind(n)
    if k == "IDENTIFIER" and n["name"] == "leverPos":
        return LEVER
    if k == "ARRAY_ACCESS" and n["index"] is not None and n["expr"]["name"] == "wireLocations":
        i = val(n["index"], env)
        need(0 <= i < len(wires), "wire index outside original array")
        return wires[i]
    if k == "METHOD_INVOCATION" and n["callee"]["member"] == "at":
        need(len(n["args"]) == 3, "not a three-coordinate grid cell")
        return tuple(val(a, env) for a in n["args"])
    raise ValueError("unresolved analog scene position")


class Analog(Schedule):
    def __init__(self, method, template, lang):
        super().__init__(method)
        self.cells = {tuple(v["pos"]): template["palette"][v["state"]] for v in template["blocks"]}
        arr, = [n["init"] for n in method["body"]["body"]
                if kind(n) == "VARIABLE" and n["name"] == "wireLocations"]
        self.wires = [tuple(a["value"] for a in n["args"]) for n in arr["init"]]
        need(len(self.wires) == len(set(self.wires)) == 15, "unexpected template wire chain")
        need(all(self.cells[p]["Name"] == "minecraft:redstone_wire" for p in self.wires),
             "wire chain must contain original wire states exclusively")
        need(self.cells[LEVER]["Name"] == "create:analog_lever" and
             self.cells[LEVER]["Properties"] == {"face": "floor", "facing": "east"} and
             self.cells[LAMP]["Name"] == "minecraft:redstone_lamp", "not the original analog fixture")
        self.lang = lang
        self.out = []
        self.texts = 0

    def emit(self, action):
        self.out.append(f"        Step({self.clock}, Action::{action}),")

    def expression(self, node, env, bind=None):
        first = len(self.events)
        out = super().expression(node, env, bind)
        if len(self.events) == first:
            return out
        e = self.events[-1]
        op = e["op"]
        c = e["chain"]
        if op == "title":
            need(c[-1]["constants"] == ["analog_lever", self.lang["create.ponder.analog_lever.header"]], "changed title")
        elif op == "configureBasePlate":
            need(c[-1]["constants"] == [0,0,5], "unexpected plate")
        elif op == "world.showSection":
            if self.clock == 0:
                self.emit("Show(BASE, ABOVE)")
                for x,y,z in self.wires:
                    self.emit(f"Show(one({x},{y},{z}), ABOVE)")
            elif self.clock == 5:
                self.emit("Show(one(4,1,0), BELOW)")
            elif self.clock == 15:
                self.emit("Show(Area([2,1,2], [2,2,2]), BELOW)")
            else:
                raise ValueError("unknown reveal")
        elif op == "overlay.showText":
            self.texts += 1
            calls = {t["call"]: t for t in c}
            k = f"text_{self.texts}"
            need("attachKeyFrame" in calls and "placeNearTarget" in calls and
                 calls["text"]["constants"][0] == self.lang[f"create.ponder.analog_lever.{k}"] and
                 calls["pointAt"]["arguments"][0]["name"] == "leverVec", "caption changed")
            self.emit(f'Cue {{len:{calls["showText"]["constants"][0]}, key:"{k}", at:{ANCHOR}, tint:None, keyframe:true}}')
        elif op == "overlay.showControls":
            calls = {t["call"]: t for t in c}
            need("rightClick" in calls and set(calls) <= {"overlay","showControls","rightClick","whileSneaking"}, "unknown controls")
            action = "SneakHands" if "whileSneaking" in calls else "Hands"
            self.emit(f"{action}({val(calls['showControls']['arguments'][-1], env)}, {ANCHOR})")
        elif op == "world.modifyBlockEntityNBT":
            target, clazz, cb = c[-1]["arguments"]
            need(target["name"] == "leverSelection" and clazz["recv"]["name"] == "AnalogLeverBlockEntity"
                 and clazz["member"] == "class" and cb["body"]["callee"]["member"] == "putInt", "not a local lever write")
            field, n = cb["body"]["args"]
            state = val(n, env)
            need(field["value"] == "State" and 0 <= state <= 15, "wrong analog NBT payload")
            self.emit(f"Analog({state})")
        elif op == "world.modifyBlock":
            target, cb, update = c[-1]["arguments"]
            pos = position(target, env, self.wires)
            prop, rhs = cb["body"]["args"]
            strength = val(rhs, env)
            need(cb["body"]["callee"]["member"] == "setValue" and prop["name"] == "power" and
                 update["value"] is False and 0 <= strength <= 15,
                 "only explicit original wire strengths")
            self.emit(f"WirePower({list(pos)}, {strength})")
        elif op == "effects.indicateRedstone":
            self.emit(f"Redstone({list(position(c[-1]['arguments'][0], env, self.wires))})")
        elif op == "world.toggleRedstonePower":
            need(c[-1]["arguments"][0]["name"] == "lamp" and self.clock == 364, "unknown lamp event")
            self.emit('Set([4,1,0], "minecraft:redstone_lamp[lit=true]")')
        else:
            raise ValueError(f"unbound analog effect {op}")
        return out


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=pathlib.Path)
    p.add_argument("binary", type=pathlib.Path)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    pin = json.loads(CENSUS.read_text())
    need(sha(args.sources) == pin["sha256_create_source"] and sha(args.binary) == pin["sha256_create_binary"], "wrong original archives")
    raw = subprocess.run(["java", str(ROOT / "tools/PonderSourceIr.java"), str(args.sources), METHOD],
                         check=True, timeout=60, capture_output=True).stdout
    with zipfile.ZipFile(args.binary) as z:
        blob = z.read("assets/create/ponder/analog_lever.nbt")
        t = template_structure(blob)
        lang = json.loads(z.read("assets/create/lang/en_us.json"))
    p = Analog(json.loads(raw)[METHOD], t, lang).run()
    need(not p.block and p.clock == 384 and p.texts == 3, "cannot project partial analog source")
    digest = "[" + ", ".join(map(str, hashlib.sha256(blob).digest())) + "]"
    output = f"""// @generated by tools/lower_ponder_analog.py from pinned original assets/source.
pub const ANALOG_INTERNAL_HASH: [u8; 32] = {digest};
pub const ANALOG_LEVER: Story = Story {{
    resource: "create:ponder/analog_lever.nbt",
    id: "analog_lever",
    ticks: 384,
    steps: &[
""" + "\n".join(p.out) + "\n    ],\n};\n"
    if args.check:
        need(OUT.read_text() == output, "analog storyboard output drift")
    else:
        OUT.write_text(output)
    print(f"analog lever: {p.clock} original ticks, {len(p.events)} exact source events, {len(p.out)} scene steps")


if __name__ == "__main__":
    main()
