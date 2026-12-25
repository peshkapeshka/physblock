#!/usr/bin/env python3
"""Source-checked Ponder circuit lowering; no Java or game behavior is executed."""
import argparse
from dataclasses import dataclass
import hashlib
import json
import pathlib
import struct
import subprocess
import zipfile

from lower_ponder import Area, DIRECTION, PALETTE, Project, bounded, member, need, rust
from trace_ponder_source import CENSUS, ROOT, UNKNOWN, chain, kind, sha, template_structure

SCENES = {
    "RedstoneScenes::poweredLatch": ("create:powered_latch", "POWERED_LATCH"),
    "RedstoneScenes::poweredToggleLatch": ("create:powered_toggle_latch", "POWERED_TOGGLE_LATCH"),
}
OUT = ROOT / "src/ponder_circuits.generated.rs"
CIRCUITS = {v[0] for v in SCENES.values()}
SWITCHES = {"minecraft:birch_button", "minecraft:stone_button", *CIRCUITS}
CIRCUIT_CELLS = {"minecraft:redstone_wire", "minecraft:redstone_lamp", *SWITCHES}


def f32(x):
    return struct.unpack("f", struct.pack("f", x))[0]


def numeric(v):
    return type(v) is int or type(v) is float


def point(values):
    return len(values) == 3 and all(numeric(v) for v in values)


@dataclass(frozen=True)
class Box:
    lo: tuple
    hi: tuple

    def adjust(self, move, a, b, c):
        delta = (a,b,c)
        lo = tuple(u + v if move else u - v for u,v in zip(self.lo,delta))
        hi = tuple(u + v for u,v in zip(self.hi,delta))
        return Box(lo,hi) if all(l < r for l,r in zip(lo,hi)) else UNKNOWN


@dataclass(frozen=True)
class Cut:
    container: Area
    excluded: Area

    def has(self, pos):
        return self.container.has(pos) and not self.excluded.has(pos)


class Circuit(Project):
    """Narrow whitelist for redstone scenes using only owned preview states."""
    def __init__(self, method, template, english, subject):
        super().__init__(method, template, english)
        self.subject = subject
        self.current = {p:dict(props) for p,(_,props,_) in self.cells.items()}
        self.touched = set()
        need(subject in CIRCUITS and sum(id_==subject for id_,_,_ in self.cells.values())==1,
             "the template must contain exactly its original latch")
        need(all(not nbt and (p[1]==0 or id_ in CIRCUIT_CELLS) for p,(id_,_,nbt) in self.cells.items()),
             "unknown circuit cells or block entity fields")

    def evaluate(self, n, env):
        base = super().evaluate(n,env)
        k = kind(n)
        if k == "FLOAT_LITERAL":
            return f32(n["value"])
        if k == "DOUBLE_LITERAL":
            return n["value"]
        if k in ("UNARY_PLUS","UNARY_MINUS"):
            v = self.evaluate(n["expr"],env)
            if numeric(v):
                return v * (-1 if k=="UNARY_MINUS" else 1)
        if k == "DIVIDE" and base is UNKNOWN:
            a,b = self.evaluate(n["left"],env),self.evaluate(n["right"],env)
            if numeric(a) and numeric(b) and b != 0:
                return f32(a/b) if kind(n["right"])=="FLOAT_LITERAL" else a/b
        if base is not UNKNOWN:
            return base
        if k == "NEW_CLASS" and n["type"]=="AABB":
            args = [self.evaluate(a,env) for a in n["args"]]
            if len(args)==1 and self.inside(args[0]):
                return Box(args[0], tuple(v+1 for v in args[0]))
        if k != "METHOD_INVOCATION" or kind(n["callee"]) != "MEMBER_SELECT":
            return UNKNOWN
        c = chain(n,self.utils)
        a = [self.evaluate(v,env) for v in n["args"]]
        if c and len(c)==2 and not c[0][1]:
            names = [p for p,_ in c]
            if names==["select","layersFrom"] and len(a)==1 and bounded(a[0],0,self.size[1]-1):
                return Area((0,a[0],0),tuple(v-1 for v in self.size))
            if names==["vector","blockSurface"] and len(a)==2 and self.inside(a[0]):
                face=member(n["args"][1],"Direction")
                if face in DIRECTION:
                    return tuple(float(v)+.5+w*.5 for v,w in zip(a[0],DIRECTION[face]))
        v = self.evaluate(n["callee"]["recv"],env)
        op = n["callee"]["member"]
        if isinstance(v,Area) and op=="substract" and len(a)==1 and isinstance(a[0],Area):
            return Cut(v,a[0])
        if isinstance(v,Box):
            if op in ("move","inflate") and point(a):
                return v.adjust(op=="move",*a)
            if op=="getCenter" and not a:
                return tuple((l+r)/2 for l,r in zip(v.lo,v.hi))
        if isinstance(v,tuple) and point(v) and all(type(p) is float for p in v) and op=="add" and point(a):
            return tuple(p+q for p,q in zip(v,a))
        return UNKNOWN

    def expression(self, n, env, bind=None):
        if kind(n)=="ASSIGNMENT" and kind(n["to"])=="IDENTIFIER":
            label = n["to"]["name"]
            val = self.evaluate(n["expr"],env)
            if isinstance(env.get(label),Box) and isinstance(val,Box):
                env.set(label,val)
                return val
        return super().expression(n,env,bind)

    def play_state(self, pos):
        name = self.cells[pos][0]
        props = self.current[pos]
        self.touched.add(pos)
        state = name+"["+",".join(f"{k}={v}" for k,v in sorted(props.items()))+"]"
        self.ops.append((self.clock,"Set",pos,state))

    def flip(self,pos,key):
        s = self.current[pos]
        need(s.get(key) in ("true","false"),f"unsupported boolean {key} at {pos}")
        s[key] = "true" if s[key]=="false" else "false"

    def scene(self, op, c, env):
        names = [name for name,_ in c]
        a = [self.evaluate(x,env) for x in c[-1][1]]
        if op=="world.showSection":
            need(names==["world","showSection"] and not c[0][1]
                 and len(a)==2 and isinstance(a[0],(Area,Cut)), "unsupported circuit section")
            direction=member(c[-1][1][1],"Direction")
            need(direction in DIRECTION,"unresolved section facing")
            sel=a[0]
            selected=sorted(p for p in self.cells if sel.has(p))
            need(bool(selected),"empty circuit reveal")
            for area in ([sel] if isinstance(sel,Area) else [Area(p,p) for p in selected]):
                self.ops.append((self.clock,"Show",area,DIRECTION[direction]))
        elif op=="world.toggleRedstonePower":
            need(names==["world","toggleRedstonePower"] and not c[0][1]
                 and len(a)==1 and isinstance(a[0],Area), "unresolved circuit toggle")
            changed=0
            for pos,(name,_,_) in sorted(self.cells.items()):
                if not a[0].has(pos):
                    continue
                if name=="minecraft:redstone_lamp":
                    self.flip(pos,"lit")
                elif name=="minecraft:redstone_wire":
                    s=self.current[pos]
                    need(s.get("power") in ("0","15"), "unsupported wire strength")
                    s["power"]="15" if s["power"]=="0" else "0"
                elif name in SWITCHES:
                    self.flip(pos,"powered")
                else:
                    need(False, f"unsupported circuit toggle of {name} at {pos}")
                self.play_state(pos)
                changed+=1
            need(changed>0,"empty circuit toggle")
        elif op=="world.cycleBlockProperty":
            klass="PoweredLatchBlock" if self.subject=="create:powered_latch" else "ToggleLatchBlock"
            need(names==["world","cycleBlockProperty"] and not c[0][1] and len(a)==2 and self.inside(a[0])
                 and self.cells.get(a[0],(None,))[0]==self.subject
                 and member(c[-1][1][1],klass)=="POWERING","only the original latch output may be cycled")
            self.flip(a[0],"powering")
            self.play_state(a[0])
        elif op=="effects.indicateRedstone":
            need(names==["effects","indicateRedstone"] and not c[0][1] and len(a)==1 and self.inside(a[0])
                 and self.cells.get(a[0],(None,))[0] in ("minecraft:birch_button","minecraft:stone_button"),
                 "expected an original pulse button")
            self.ops.append((self.clock,"Redstone",a[0]))
        elif op=="addKeyframe":
            need(names==["addKeyframe"] and not a,"unresolved keyframe")
            self.ops.append((self.clock,"Marker"))
        elif op=="overlay.showControls":
            conf=[self.evaluate(x,env) for x in c[1][1]]
            need(names==["overlay","showControls","rightClick"] and not c[0][1] and not a and len(conf)==3
                 and isinstance(conf[0],tuple) and point(conf[0])
                 and member(c[1][1][1],"Pointing")=="DOWN" and bounded(conf[2],1,250),
                 "only the original downwards empty-hand control is supported")
            self.ops.append((self.clock,"Hands",conf[2],conf[0]))
        elif op=="overlay.chaseBoundingBoxOutline":
            color=member(c[-1][1][0],"PonderPalette") if len(a)==4 else None
            need(names==["overlay","chaseBoundingBoxOutline"] and not c[0][1]
                 and color in PALETTE and isinstance(a[1],Box)
                 and a[1] is a[2] and bounded(a[3],1,250),"unknown moving box or bounding box arguments")
            self.ops.append((self.clock,"Outline",a[3],PALETTE[color],a[1].lo,a[1].hi))
        elif op in ("configureBasePlate","idle","title","overlay.showText"):
            super().scene(op,c,env)
        else:
            need(False,"unimplemented circuit instruction")

    def compile(self):
        self.run()
        if self.block:
            self.ops.clear()
            raise ValueError(self.block)
        names={self.cells[p][0] for p in self.touched}
        need(self.base and self.clock>0 and self.subject in names and "minecraft:redstone_lamp" in names
             and self.spoken==4,"missing original circuit transitions")
        end=max([self.clock] + [a[0]+a[2] for a in self.ops if a[1] in ("Cue","Outline","Hands")])
        return self.title,end,self.ops


def render(const, resource, raw, story):
    name,end,ops=story
    lines=[f"pub const {const}_HASH: [u8; 32] = {rust(tuple(hashlib.sha256(raw).digest()))};",
           f"pub const {const}: Story = Story {{", f"    resource: {rust(resource)},",
           f"    id: {rust(name)},", f"    ticks: {end},","    steps: &["]
    for tick,op,*a in ops:
        if op=="Cue":
            count,key,pos,color,mark=a
            tint="None" if color is None else f"Some(0x{color:08x})"
            args=f" {{ len: {count}, key: {rust(key)}, at: {rust(pos)}, tint: {tint}, keyframe: {rust(mark)} }}"
        elif op=="Outline":
            ln,color,lo,hi=a
            args=f"({ln}, 0x{color:08x}, {rust(lo)}, {rust(hi)})"
        elif op=="Marker":
            args=""
        else:
            args="("+", ".join(map(rust,a))+")"
        lines.append(f"        Step({tick}, Action::{op}{args}),")
    return "\n".join(lines+["    ],","};",""])


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources",type=pathlib.Path)
    p.add_argument("binary",type=pathlib.Path)
    p.add_argument("--check",action="store_true")
    a=p.parse_args()
    census=json.loads(CENSUS.read_text())
    need(sha(a.sources)==census["sha256_create_source"] and sha(a.binary)==census["sha256_create_binary"],
         "requires pinned Create 6.0.10-280 JARs")
    methods=json.loads(subprocess.run(["java",str(ROOT/"tools/PonderSourceIr.java"),str(a.sources),*SCENES],
                       check=True,capture_output=True,text=True,timeout=60).stdout)
    compiled=["// @generated by tools/lower_ponder_circuits.py; do not edit.\n"]
    with zipfile.ZipFile(a.binary) as z:
        english=json.loads(z.read("assets/create/lang/en_us.json"))
        for source,(subject,const) in SCENES.items():
            resource,=(r["template"] for r in census["records"] if r["storyboard"]==source and r["subjects"]==[subject])
            raw=z.read("assets/create/"+resource.split(":")[1])
            circuit=Circuit(methods[source],template_structure(raw),english,subject)
            compiled.append(render(const,resource,raw,circuit.compile()))
    text="\n".join(compiled)
    if a.check:
        need(text==OUT.read_text(),"stale circuit timelines")
    else:
        OUT.write_text(text)


if __name__=="__main__":
    main()
