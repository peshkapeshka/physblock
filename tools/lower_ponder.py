#!/usr/bin/env python3
"""Lower a deliberately small, checked Create Ponder subset to native preview steps."""
import argparse
from dataclasses import dataclass
import json
import math
import pathlib
import re
import subprocess
import zipfile

from trace_ponder_source import (
    CENSUS, ROOT, UNKNOWN, Schedule, UnknownControl, chain, first_operation,
    kind, scalar, sha, template_structure,
)

# Implemented semantic subset. Adding another storyboard requires native review;
# compiling a report alone never exposes a story in the game.
NEXT = "DeployerScenes::redstone"
PRESS = "ProcessingScenes::pressing"
GEARBOX = "KineticsScenes::gearbox"
RUST = ROOT / "src/ponder_deployer.generated.rs"
NEGATIVE = ROOT / "docs/ponder-lowering-blockers.json"
DIRECTION = {
    "UP": (0, 1, 0), "DOWN": (0, -1, 0), "EAST": (1, 0, 0),
    "WEST": (-1, 0, 0), "NORTH": (0, 0, -1), "SOUTH": (0, 0, 1),
}
PALETTE = {"RED": 0xFF_FF5D6C, "GREEN": 0xFF_8CBA51, "WHITE": 0xFF_EEEEEE}
KINETIC = {"create:deployer", "create:shaft", "create:cogwheel", "create:large_cogwheel"}
AIR = {"minecraft:air", "minecraft:cave_air", "minecraft:void_air", "minecraft:structure_void"}


def need(ok, message):
    if not ok:
        raise ValueError(message)


@dataclass(frozen=True)
class Area:
    a: tuple
    b: tuple

    def has(self, pos):
        return all(min(a, b) <= v <= max(a, b) for a, b, v in zip(self.a, self.b, pos))


def bounded(t, lo, hi):
    return type(t) is int and lo <= t <= hi


def member(n, root):
    if kind(n) == "MEMBER_SELECT" and kind(n["recv"]) == "IDENTIFIER" and n["recv"]["name"] == root:
        return n["member"]
    return None


def literal_float(n, env):
    if kind(n) == "FLOAT_LITERAL":
        return n["value"]
    if kind(n) in ("UNARY_MINUS", "UNARY_PLUS") and kind(n["expr"]) == "FLOAT_LITERAL":
        return n["expr"]["value"] * (-1 if kind(n) == "UNARY_MINUS" else 1)
    return scalar(n, env)


class Project(Schedule):
    """Use the source scheduler, but reject every unprojectable evaluated node."""

    def __init__(self, method, template, english):
        super().__init__(method)
        self.utils = {p["name"] for p in method["parameters"] if p["type"] == "SceneBuildingUtil"}
        self.size = template["size"]
        self.cells = {}
        self.ops = []
        self.spoken = 0
        self.title = None
        self.base = False
        self.motion = {}
        self.english = english
        need(len(self.size) == 3 and all(bounded(n, 1, 16) for n in self.size),
             "template outside 16×16×16 scene budget")
        need(len(template["blocks"]) <= 384 and not template.get("entities"), "template cells/entities outside subset")
        palette = template.get("palette")
        need(palette is not None, "variant palettes unsupported")
        for cell in template["blocks"]:
            pos = tuple(cell["pos"])
            need(self.inside(pos) and pos not in self.cells, "malformed template positions")
            state = palette[cell["state"]]
            if state["Name"] not in AIR:
                self.cells[pos] = (state["Name"], state.get("Properties", {}), cell.get("nbt", {}))
        self.signals = {}
        self.rendered_kinetics = set()

    def inside(self, pos):
        return isinstance(pos,tuple) and len(pos) == 3 and all(bounded(x,0,n-1) for x,n in zip(pos,self.size))

    def evaluate(self, node, env):
        value = literal_float(node, env)
        if value is not UNKNOWN:
            return value
        c = chain(node, self.utils)
        if c is None:
            return UNKNOWN
        names = [op for op, _ in c]
        if len(c) != 2 or c[0][1]:
            return UNKNOWN
        args = [self.evaluate(a, env) for a in c[-1][1]]
        if names == ["grid", "at"] and all(bounded(v,0,15) for v in args) and self.inside(tuple(args)):
            return tuple(args)
        if names == ["select", "layer"] and len(args) == 1 and bounded(args[0],0,self.size[1]-1):
            return Area((0,args[0],0), (self.size[0]-1,args[0],self.size[2]-1))
        if names == ["select", "fromTo"] and len(args)==6 and self.inside(tuple(args[:3])) and self.inside(tuple(args[3:])):
            return Area(tuple(args[:3]),tuple(args[3:]))
        if names == ["select", "position"] and len(args)==1 and self.inside(args[0]):
            return Area(args[0],args[0])
        if names == ["vector", "topOf"] and len(args)==1 and self.inside(args[0]):
            x,y,z = args[0]
            return (x+.5,y+1.,z+.5)
        return UNKNOWN

    def walk(self, node, env):
        # The base auditor is intentionally permissive for evidence extraction;
        # the renderer compiler accepts only a straight-line Java subset today.
        if node is not None and kind(node) not in ("BLOCK","VARIABLE","EXPRESSION_STATEMENT"):
            raise UnknownControl(f"line {node['line']}: unsupported lowering statement {kind(node)}")
        if kind(node) == "VARIABLE" and kind(node["init"]) == "NEW_CLASS" and node["init"]["type"] == "CreateSceneBuilder":
            args = node["init"]["args"]
            if len(args) != 1 or kind(args[0]) != "IDENTIFIER" or args[0]["name"] not in self.roots:
                raise UnknownControl(f"line {node['line']}: unrecognized builder alias")
        super().walk(node, env)

    def expression(self, node, env, bind=None):
        c = chain(node,self.roots)
        op = first_operation(c) if c else "expression"
        try:
            if c:
                need(bind is None, "scene handle output unsupported")
                self.scene(op, c, env)
                return UNKNOWN
            v = self.evaluate(node,env)
            need(bind is not None and v is not UNKNOWN, "unresolved binding or side effect")
            return v
        except ValueError as exc:
            raise UnknownControl(f"line {node['line']}, tick {self.clock}: {op}: {exc}") from exc

    def scene(self, op, chain_, env):
        names = [name for name,_ in chain_]
        args = [[self.evaluate(node,env) for node in raw] for _,raw in chain_]
        static = {
            "title":["title"], "configureBasePlate":["configureBasePlate"], "idle":["idle"],
            "world.showSection":["world","showSection"],
            "world.toggleRedstonePower":["world","toggleRedstonePower"],
            "world.moveDeployer":["world","moveDeployer"],
            "effects.indicateRedstone":["effects","indicateRedstone"],
        }
        if op == "overlay.showText":
            self.overlay(names,args,chain_)
            return
        need(op in static,"no implemented native lowering")
        need(names == static[op] and all(not a for a in args[:-1]), "unsupported arguments/chain")
        a = args[-1]
        if op == "title":
            need(self.clock == 0 and self.title is None and len(a)==2 and all(type(v) is str for v in a)
                 and re.fullmatch(r"[a-z0-9_]+",a[0]), "invalid/multiple titles")
            need(self.english.get(f"create.ponder.{a[0]}.header")==a[1], "original title localization differs")
            self.title = a[0]
        elif op == "configureBasePlate":
            need(self.clock==0 and not self.base and a==[0,0,5],"current preview supports only the centred 5-wide base")
            self.base = True
        elif op == "idle":
            need(len(a)==1 and bounded(a[0],0,4096-self.clock),"unresolved or out-of-budget delay")
            self.clock += a[0]
        elif op == "world.showSection":
            need(len(a)==2 and isinstance(a[0],Area),"unresolved selection")
            direction = member(chain_[-1][1][1],"Direction")
            need(direction in DIRECTION,"unsupported section facing")
            for pos,(id_,_,nbt) in self.cells.items():
                if not a[0].has(pos) or not id_.startswith("create:") or pos in self.rendered_kinetics:
                    continue
                # Fail closed instead of showing a silent static replacement for
                # new animated Create blocks or unrecognised preview BE data.
                rpm = nbt.get("Speed",UNKNOWN)
                need(id_ in KINETIC and type(rpm) in (int,float) and math.isfinite(rpm) and abs(rpm)<=256,
                     f"unknown kinetic seed at {pos} ({id_})")
                if id_ == "create:deployer":
                    need(nbt.get("Mode")=="USE" and nbt.get("State")=="WAITING" and "HeldItem" not in nbt
                         and nbt.get("Filter",{}).get("id")=="minecraft:air" and nbt.get("Timer")==0,
                         f"unsupported Deployer preview fields at {pos}")
                self.ops.append((0,"Spin",Area(pos,pos),float(rpm)))
                self.rendered_kinetics.add(pos)
            self.ops.append((self.clock,"Show",a[0],DIRECTION[direction]))
        elif op == "world.toggleRedstonePower":
            need(len(a)==1 and isinstance(a[0],Area),"unresolved circuit selection")
            changed = set()
            for pos,(id_,props,_) in self.cells.items():
                if not a[0].has(pos):
                    continue
                if id_=="minecraft:lever" and props.get("powered") in ("true","false"):
                    active = props["powered"]=="true"
                elif id_=="minecraft:redstone_wire" and props.get("power") in ("15","0"):
                    active = props["power"]=="15"
                else:
                    need(False,f"unsupported redstone state in selection at {pos}")
                next_value = not self.signals.get(pos,active)
                self.signals[pos] = next_value
                changed.add(next_value)
            need(len(changed)==1,"empty or mixed-power selection needs an actual per-cell toggle")
            self.ops.append((self.clock,"Power",a[0],changed.pop()))
        elif op == "effects.indicateRedstone":
            need(len(a)==1 and self.inside(a[0]) and self.cells.get(a[0],(None,))[0]=="minecraft:lever",
                 "only real source lever redstone flashes supported")
            self.ops.append((self.clock,"Redstone",a[0]))
        elif op == "world.moveDeployer":
            need(len(a)==3 and self.inside(a[0]) and self.cells.get(a[0],(None,))[0]=="create:deployer"
                 and a[0] in self.rendered_kinetics, "missing rendered Deployer target")
            need(type(a[1]) in (int,float) and math.isfinite(a[1]) and bounded(a[2],1,120),"unsupported arm delta/duration")
            at,delta,dur = a
            until,distance = self.motion.get(at,(0,0.))
            need(self.clock>=until and 0<=distance+delta<=21/16,"overlap or arm range unsupported")
            self.motion[at] = (self.clock+dur, distance+delta)
            self.ops.append((self.clock,"DeployerMove",at,float(delta),dur))

    def overlay(self,names,args,raw):
        need(names[:2]==["overlay","showText"] and not args[0] and len(args[1])==1
             and bounded(args[1][0],1,1000),"unsupported overlay start")
        tail = names[2:]
        need("text" in tail and set(tail) <= {"colored","attachKeyFrame","pointAt","placeNearTarget","text"}
             and len(tail)==len(set(tail)),"unknown/duplicate overlay modifier")
        opts = dict(zip(tail,args[2:]))
        need("pointAt" in opts and "placeNearTarget" in opts and not opts["placeNearTarget"],"unsupported text anchor/layout")
        point = opts["pointAt"]
        need(len(point)==1 and isinstance(point[0],tuple) and len(point[0])==3
             and all(type(x) is float for x in point[0]),"unresolved caption vector")
        colour = None
        if "colored" in opts:
            c = raw[names.index("colored")][1]
            colour = member(c[0],"PonderPalette") if len(c)==1 else None
            need(colour in PALETTE,"unknown caption colour")
        need(not opts.get("attachKeyFrame"),"unsupported keyframe arguments")
        self.spoken += 1
        key = f"text_{self.spoken}"
        need(self.title and len(opts["text"])==1
             and self.english.get(f"create.ponder.{self.title}.{key}")==opts["text"][0],"original localized caption differs")
        self.ops.append((self.clock,"Cue",args[1][0],key,point[0],PALETTE.get(colour), "attachKeyFrame" in opts))

    def compile(self):
        self.run()
        if self.block:
            # Not even the plausible prefix is exportable as a playable scene.
            self.ops.clear()
            raise ValueError(self.block)
        need(self.title and self.base and self.motion and self.clock>0,"no complete supported machine scene")
        need(all(t<=self.clock and loc==0 for t,loc in self.motion.values()),"unfinished arm path")
        # Last caption's original hold outlives the last blocking idle.
        end = max([self.clock] + [a[0]+a[2] for a in self.ops if a[1]=="Cue"])
        return self.title,end,sorted(self.ops,key=lambda a:a[0])


def rust(x):
    if type(x) is bool:
        return "true" if x else "false"
    if type(x) is str:
        return json.dumps(x,ensure_ascii=False)
    if type(x) in (int,float):
        return str(x)
    if isinstance(x,tuple):
        return "["+", ".join(map(rust,x))+"]"
    if isinstance(x,Area):
        return f"Area({rust(x.a)}, {rust(x.b)})"
    raise ValueError(f"unsupported Rust field {x!r}")


def render(name, template_id, blob, scene):
    id_, ticks, ops = scene
    import hashlib
    sums = tuple(hashlib.sha256(blob).digest())
    lines = ["// @generated by tools/lower_ponder.py; do not edit.",
             f"// Create 6.0.10-280 / {name}.",
             f"pub const DEPLOYER_TEMPLATE_HASH: [u8; 32] = {rust(sums)};",
             "pub const DEPLOYER_REDSTONE: Story = Story {",
             f"    resource: {rust(template_id)},",
             f"    id: {rust(id_)},",
             f"    ticks: {ticks},",
             "    steps: &["]
    for t, op, *fields in ops:
        if op=="Cue":
            len_,key,at,tint,keyframe = fields
            colour = "None" if tint is None else f"Some(0x{tint:08x})"
            field = f"{{ len: {len_}, key: {rust(key)}, at: {rust(at)}, tint: {colour}, keyframe: {rust(keyframe)} }}"
        else:
            field = "("+", ".join(map(rust,fields))+")"
        lines.append(f"        Step({t}, Action::{op}{field}),")
    return "\n".join(lines+["    ],","};",""])


def blocked(method):
    s = Schedule(method).run()
    return {"status":"not_lowered","clock_stop":s.block,"unsupported":[
        {"operation":op,"line":line,"tick":tick,"requires":group}
        for op,line,tick,group in sorted({
            (v["op"],v["line"],v["tick"],v["category"]) for v in s.events
            if v["category"] in ("shared_depth","scene_item_track","isolated_mechanical_data","unmapped")
        },key=lambda v:(v[2],v[1],v[0]))
    ]}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources",type=pathlib.Path)
    p.add_argument("binary",type=pathlib.Path)
    mode=p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check",action="store_true")
    mode.add_argument("--write",action="store_true")
    args=p.parse_args()
    census=json.loads(CENSUS.read_text())
    need(sha(args.sources)==census["sha256_create_source"] and sha(args.binary)==census["sha256_create_binary"],
         "source/binary are not the pinned Create JARs")
    parsed=json.loads(subprocess.run(
        ["java",str(ROOT/"tools/PonderSourceIr.java"),str(args.sources),NEXT,PRESS,GEARBOX],
        check=True,capture_output=True,text=True,timeout=60).stdout)
    id_,= (r["template"] for r in census["records"] if r["storyboard"]==NEXT and r["subjects"]==["create:deployer"])
    with zipfile.ZipFile(args.binary) as jar:
        blob=jar.read("assets/create/"+id_.split(":")[1])
        en=json.loads(jar.read("assets/create/lang/en_us.json"))
        scene=Project(parsed[NEXT],template_structure(blob),en).compile()
        rejected = {}
        for name in (PRESS,GEARBOX):
            negative_id, = {r["template"] for r in census["records"] if r["storyboard"]==name}
            negative=template_structure(jar.read("assets/create/"+negative_id.split(":")[1]))
            try:
                Project(parsed[name],negative,en).compile()
            except ValueError as exc:
                rejected[name]={**blocked(parsed[name]),"strict_compiler_error":str(exc)}
            else:
                raise SystemExit(f"unreviewed storyboard unexpectedly lowered: {name}")
    report={"format":"physblock-ponder-lowering-review/v1","status":"source projection, no game or full Ponder parity claim",
            "staged":{"storyboard":NEXT,"template":id_,"action_count":len(scene[2]),"frames":scene[1],
                      "limit":["settled section reveals","projected text/indicator layout","no hover-W"]},
            "blocked":rejected}
    for path, content in ((RUST,render(NEXT,id_,blob,scene)),(NEGATIVE,json.dumps(report,indent=2,ensure_ascii=False)+"\n")):
        if args.check:
            need(path.read_text()==content,f"stale generated output: {path.name}")
        else:
            path.write_text(content)


if __name__=="__main__":
    main()
