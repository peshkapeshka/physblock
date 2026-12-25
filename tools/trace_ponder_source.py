#!/usr/bin/env python3
"""Read-only storyboard trace for exact-source porting; no upstream Java is executed."""
import argparse
import collections
import hashlib
import gzip
import io
import json
import operator
import pathlib
import subprocess
import struct
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
CENSUS = ROOT / "docs/ponder-6.0.10-census.json"
FOCUS = ("create:mechanical_press", "create:mechanical_mixer",
         "create:deployer", "create:mechanical_roller")
OUT = ROOT / "docs/ponder-source-checkpoint.json"
UNKNOWN = object()
MODES = {
    # On the unchanged SDK these are information, not a writer into the game.
    "direct_projection": {
        "title", "idle", "configureBasePlate", "rotateCameraY",
        "world.setKineticSpeed", "world.setBlock", "world.setBlocks",
    },
    # A rendering aid is available but differs; never count this as exact.
    "preview_only": {
        "showBasePlate", "world.showSection", "overlay.showText",
        "overlay.showControls", "effects.indicateSuccess", "effects.indicateRedstone",
        "world.toggleRedstonePower", "overlay.showFilterSlotInput", "markAsFinished",
    },
    "shared_depth": {
        "world.hideSection", "world.showIndependentSection", "world.hideIndependentSection",
        "world.showSectionAndMerge", "world.makeSectionIndependent", "world.moveSection",
        "world.rotateSection", "world.setSectionRotationCenter", "world.setSectionTransformCenter",
    },
    "isolated_mechanical_data": {
        "world.modifyBlockEntity", "world.modifyBlockEntityNBT", "world.modifyEntities",
        "world.modifyBlock", "world.modifyBlocks", "world.modifyKineticSpeed",
        "world.connectCrafterInvs", "world.setFilterData",
    },
    "scene_item_track": {
        "world.createItemOnBeltLike", "world.createItemOnBelt", "world.createItemEntity",
        "world.removeItemsFromBelt", "world.stallBeltItem", "world.modifyEntity", "world.createEntity",
    },
}
CLASSIFY = {op: group for group, ops in MODES.items() for op in ops}


class UnknownControl(Exception):
    pass


class Env:
    def __init__(self, parent=None):
        self.parent, self.values = parent, {}

    def get(self, key):
        if key in self.values:
            return self.values[key]
        return self.parent.get(key) if self.parent else UNKNOWN

    def set(self, key, value):
        if key in self.values or not self.parent:
            self.values[key] = value
        else:
            self.parent.set(key, value)


def kind(node):
    return node.get("kind") if node is not None else None


def i32(x):
    return ((x + 2**31) % 2**32) - 2**31


def scalar(n, env):
    k = kind(n)
    if k in ("BOOLEAN_LITERAL", "INT_LITERAL", "STRING_LITERAL"):
        return n["value"]
    if k == "IDENTIFIER":
        return env.get(n["name"])
    if k == "PARENTHESIZED":
        return scalar(n["expr"], env)
    if k == "NEW_ARRAY" and isinstance(n["init"], list):
        return [scalar(v, env) for v in n["init"]]
    if k == "ARRAY_ACCESS":
        array, index = scalar(n["expr"],env), scalar(n["index"],env)
        if isinstance(array, list) and type(index) is int and 0 <= index < len(array):
            return array[index]
    if k in ("UNARY_MINUS", "UNARY_PLUS", "BITWISE_COMPLEMENT"):
        v = scalar(n["expr"], env)
        if type(v) is int:
            return i32({"UNARY_MINUS":operator.neg, "UNARY_PLUS":operator.pos,
                        "BITWISE_COMPLEMENT":operator.invert}[k](v))
    if k == "LOGICAL_COMPLEMENT":
        v = scalar(n["expr"],env)
        if type(v) is bool:
            return not v
    if k == "CONDITIONAL_EXPRESSION":
        v = scalar(n["cond"], env)
        if type(v) is bool:
            return scalar(n["then"] if v else n["else"], env)
    if k in ("CONDITIONAL_AND", "CONDITIONAL_OR"):
        x = scalar(n["left"], env)
        if type(x) is bool:
            if (k == "CONDITIONAL_AND" and not x) or (k == "CONDITIONAL_OR" and x):
                return x
            y = scalar(n["right"], env)
            if type(y) is bool:
                return y
    if k in ("PLUS", "MINUS", "MULTIPLY", "DIVIDE", "REMAINDER", "LESS_THAN",
             "LESS_THAN_EQUAL", "GREATER_THAN", "GREATER_THAN_EQUAL", "EQUAL_TO", "NOT_EQUAL_TO"):
        x, y = scalar(n["left"],env), scalar(n["right"],env)
        if type(x) is int and type(y) is int:
            if k in ("DIVIDE", "REMAINDER"):
                if y != 0:
                    div = abs(x) // abs(y) * (-1 if (x<0) != (y<0) else 1)
                    return i32(div if k == "DIVIDE" else x-div*y)
            else:
                v = {
                    "PLUS":operator.add, "MINUS":operator.sub, "MULTIPLY":operator.mul,
                    "LESS_THAN":operator.lt, "LESS_THAN_EQUAL":operator.le,
                    "GREATER_THAN":operator.gt, "GREATER_THAN_EQUAL":operator.ge,
                    "EQUAL_TO":operator.eq, "NOT_EQUAL_TO":operator.ne,
                }[k](x,y)
                return i32(v) if type(v) is int else v
    return UNKNOWN


def chain(n, roots):
    if kind(n) == "IDENTIFIER" and n["name"] in roots:
        return []
    if kind(n) != "METHOD_INVOCATION" or kind(n["callee"]) != "MEMBER_SELECT":
        return None
    receiver = chain(n["callee"]["recv"], roots)
    if receiver is None:
        return None
    return receiver + [(n["callee"]["member"], n["args"])]


def first_operation(c):
    base = c[0][0]
    return ".".join(op for op, _ in c[:2]) if base in ("world","effects","overlay","special","debug") else base


def readable_binding(n, env):
    v = scalar(n, env)
    return None if v is UNKNOWN or isinstance(v,list) else v


def contains_root(node, roots):
    if isinstance(node,list):
        return any(contains_root(x,roots) for x in node)
    if isinstance(node,dict):
        return kind(node)=="IDENTIFIER" and node["name"] in roots or any(
            contains_root(value,roots) for value in node.values()
        )
    return False


class Schedule:
    """Partial evaluation of Java statement scheduling, never world/UI execution.

    Preserve calls in precise source order, including result variable for handles.
    If a condition, delay, or unfamiliar control statement could change ordering,
    stop instead of guessing any subsequent timestamp.
    """
    def __init__(self, method):
        self.clock = 0
        self.events = []
        self.steps = 0
        self.roots = {p["name"] for p in method["parameters"] if p["type"] in ("SceneBuilder","CreateSceneBuilder")}
        self.method = method
        self.block = None

    def run(self):
        try:
            self.walk(self.method["body"], Env())
        except UnknownControl as e:
            self.block = str(e)
        return self

    def budget(self,n):
        self.steps += 1
        if self.steps > 50_000:
            raise UnknownControl(f"line {n['line']}: statement budget")

    def expression(self,n,env,bind=None):
        k = kind(n)
        if k is None:
            return UNKNOWN
        c = chain(n,self.roots)
        if c:
            if len(c)==1 and c[0][0] in ("world","effects","overlay","special","debug"):
                raise UnknownControl(f"line {n['line']}: unresolved scene facade alias")
            op = first_operation(c)
            if op == "idle":
                args = c[0][1]
                v = scalar(args[0],env) if len(args)==1 else UNKNOWN
                if type(v) is not int or not 0 <= v <= 100_000:
                    raise UnknownControl(f"line {n['line']}: unresolved scene idle")
                self.clock += v
            else:
                self.events.append({
                    "tick": self.clock, "line": n["line"], "op": op,
                    "category": CLASSIFY.get(op,"unmapped"),
                    "bind": bind,
                    "chain": [{"call": name, "arguments": args,
                               "constants": [readable_binding(a,env) for a in args]} for name,args in c],
                })
            return UNKNOWN
        if k in ("ASSIGNMENT","PLUS_ASSIGNMENT","MINUS_ASSIGNMENT") and kind(n["to"])=="IDENTIFIER":
            key=n["to"]["name"]
            val=self.expression(n["expr"],env,key)
            if k != "ASSIGNMENT":
                old = env.get(key)
                val = i32(old+val if k=="PLUS_ASSIGNMENT" else old-val) if type(old) is type(val) is int else UNKNOWN
            env.set(key,val)
            return val
        if k in ("POSTFIX_INCREMENT","PREFIX_INCREMENT","POSTFIX_DECREMENT","PREFIX_DECREMENT") and kind(n["expr"])=="IDENTIFIER":
            key=n["expr"]["name"]
            old=env.get(key)
            new=i32(old + (1 if k.endswith("INCREMENT") else -1)) if type(old) is int else UNKNOWN
            env.set(key,new)
            return old if k.startswith("POSTFIX") else new
        if k=="METHOD_INVOCATION" and (kind(n["callee"])=="IDENTIFIER" or contains_root(n,self.roots)):
            raise UnknownControl(f"line {n['line']}: unresolved scene helper")
        if k in ("NEW_CLASS","CONDITIONAL_EXPRESSION","NEW_ARRAY") and contains_root(n,self.roots):
            raise UnknownControl(f"line {n['line']}: unresolved scene expression")
        return scalar(n,env)

    def walk(self,n,env):
        if n is None:
            return
        self.budget(n)
        k=kind(n)
        if k=="BLOCK":
            block=Env(env)
            for v in n["body"]:
                self.walk(v,block)
        elif k=="VARIABLE":
            name=n["name"]
            a=n["init"]
            if kind(a)=="NEW_CLASS" and a["type"]=="CreateSceneBuilder":
                if len(a["args"])!=1 or not contains_root(a["args"][0],self.roots):
                    raise UnknownControl(f"line {n['line']}: unrecognized scene builder")
                self.roots.add(name)
                env.values[name]=UNKNOWN
            else:
                env.values[name]=self.expression(a,env,name)
        elif k=="EXPRESSION_STATEMENT":
            self.expression(n["expr"],env)
        elif k=="IF":
            predicate=scalar(n["cond"],env)
            if type(predicate) is not bool:
                raise UnknownControl(f"line {n['line']}: unresolved branch")
            self.walk(n["then"] if predicate else n["else"],Env(env))
        elif k=="FOR_LOOP":
            loop=Env(env)
            for v in n["init"]:
                self.walk(v,loop)
            for _ in range(1024):
                predicate=scalar(n["cond"],loop)
                if predicate is False:
                    return
                if predicate is not True:
                    break
                self.walk(n["body"],Env(loop))
                for v in n["update"]:
                    self.walk(v,loop)
            raise UnknownControl(f"line {n['line']}: variable or unbounded loop")
        elif k=="ENHANCED_FOR_LOOP":
            items=scalar(n["items"],env)
            if not isinstance(items,list) or len(items)>1024:
                raise UnknownControl(f"line {n['line']}: variable collection")
            for v in items:
                each=Env(env)
                each.values[n["var"]["name"]]=v
                self.walk(n["body"],each)
        else:
            raise UnknownControl(f"line {n['line']}: unsupported {k}")


def static_operations(node, roots):
    out=set()
    def visit(n):
        if isinstance(n,list):
            for v in n: visit(v)
        if isinstance(n,dict):
            if kind(n)=="VARIABLE" and kind(n["init"])=="NEW_CLASS" and n["init"]["type"]=="CreateSceneBuilder":
                roots.add(n["name"])
            c=chain(n,roots)
            if c:
                op=first_operation(c)
                if op not in ("world","effects","overlay","special","debug","idle"):
                    out.add(op)
            for v in n.values(): visit(v)
    visit(node)
    return sorted(out)


def template_structure(blob):
    # Source-audit evidence from the pinned JAR, never a runtime world load.
    limit=4_194_304
    if len(blob)>262_144:
        raise ValueError("oversized compressed template")
    with gzip.GzipFile(fileobj=io.BytesIO(blob)) as compressed:
        decoded=compressed.read(limit+1)
    if len(decoded)>limit:
        raise ValueError("oversized decompressed template")
    reader=io.BytesIO(decoded)

    def grab(n):
        if n<0 or n>limit:
            raise ValueError("invalid NBT range")
        v=reader.read(n)
        if len(v)!=n:
            raise ValueError("truncated NBT")
        return v

    def ints(fmt):
        return struct.unpack(">"+fmt,grab(struct.calcsize(fmt)))[0]

    def string():
        return grab(ints("H")).decode("utf-8")

    def seq_len():
        v=ints("i")
        if not 0 <= v <= 40_000: raise ValueError("invalid NBT list")
        return v

    def val(t, depth):
        if depth>20:
            raise ValueError("deep NBT")
        if 1<=t<=6: return ints("bhiqfd"[t-1])
        if t==7: return grab(seq_len())
        if t==8: return string()
        if t==9:
            child=ints("b")
            n=seq_len()
            if n and child==0: raise ValueError("invalid NBT child tag")
            return [val(child,depth+1) for _ in range(n)]
        if t==10:
            out={}
            while tag:=ints("b"):
                key=string()
                if key in out: raise ValueError("duplicate NBT key")
                out[key]=val(tag,depth+1)
            return out
        if t in (11,12): return [ints("i" if t==11 else "q") for _ in range(seq_len())]
        raise ValueError("invalid NBT tag")

    if ints("b")!=10: raise ValueError("invalid NBT root")
    string()
    root=val(10,0)
    if reader.read(1): raise ValueError("trailing NBT bytes")
    return root


def template_metrics(blob):
    root=template_structure(blob)
    size, blocks=root["size"],root["blocks"]
    palette=root.get("palette")
    if palette is None:
        palette=root["palettes"][0]
    return {
        "size":size, "cells":len(blocks), "palette_states":len(palette),
        "cells_with_nbt":sum("nbt" in cell for cell in blocks),
        "entities":len(root.get("entities",[])),
        "fits_611d1b0_geometry_budget":max(size)<=16 and len(blocks)<=384,
    }


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources",type=pathlib.Path)
    p.add_argument("binary",type=pathlib.Path)
    p.add_argument("--all",action="store_true",help="inspect all registered methods instead of press, mixer, deployer, roller")
    p.add_argument("--ir",type=pathlib.Path,help="write structured AST/timeline to a scratch output, not bundled game data")
    p.add_argument("--check",action="store_true",help="check committed focus checkpoint")
    p.add_argument("--write-checkpoint",action="store_true")
    args=p.parse_args()
    if args.all and (args.check or args.write_checkpoint):
        p.error("the checked checkpoint uses only the focus subjects")
    census=json.loads(CENSUS.read_text())
    if sha(args.sources)!=census["sha256_create_source"] or sha(args.binary)!=census["sha256_create_binary"]:
        raise SystemExit("source or binary is not the pinned Create 6.0.10-280")

    records=[r for r in census["records"] if args.all or any(s in FOCUS for s in r["subjects"])]
    methods=sorted({r["storyboard"] for r in records})
    response = subprocess.run(
        ["java", str(ROOT/"tools/PonderSourceIr.java"), str(args.sources), *methods],
        check=True, capture_output=True, text=True, timeout=60,
    )
    ir=json.loads(response.stdout)
    digest={}
    with zipfile.ZipFile(args.binary) as jar:
        by_method=collections.defaultdict(list)
        for r in records:
            by_method[r["storyboard"]].append(r)
        for name, bindings in by_method.items():
            method=ir[name]
            ts=Schedule(method).run()
            possible=static_operations(method["body"],ts.roots.copy())
            unresolved=collections.defaultdict(list)
            for op in possible:
                group=CLASSIFY.get(op,"unmapped")
                if group!="direct_projection":
                    unresolved[group].append(op)
            aliases={}
            for r in bindings:
                template=r["template"]
                if template not in aliases:
                    blob=jar.read("assets/create/"+template.split(":",1)[1])
                    aliases[template]={
                        "sha256":hashlib.sha256(blob).hexdigest(),
                        "nbt":template_metrics(blob),
                        "subjects":set(),"statuses":set(),
                    }
                aliases[template]["subjects"].update(r["subjects"])
                aliases[template]["statuses"].add(r["port_status"])
            digest[name]={
                "source":method["source"].removeprefix("/"),
                "line":method["line"],
                "templates": {template:{"sha256":t["sha256"],"nbt":t["nbt"],"subjects":sorted(t["subjects"]),
                                       "runtime_port_status":sorted(t["statuses"])}
                              for template,t in sorted(aliases.items())},
                "timeline_status":"exact_source_clock" if ts.block is None else "prefix_only",
                "scheduled_events":len(ts.events),"clock_ticks_extracted":ts.clock,
                "stop_reason":ts.block,
                "native_render_requirements":dict(sorted(unresolved.items())),
                "additional_direct_calls":possible,
            }
            if args.ir:
                method.update(timeline=ts.events, stop_reason=ts.block, clock=ts.clock)
    output=json.dumps({
        "format":"physblock-ponder-source-audit/v1",
        "basis":"The trace is read-only source evidence, never a conversion to runtime scenes or a game test.",
        "scenes":digest,
    },ensure_ascii=False,indent=2)+"\n"
    if args.check:
        if OUT.read_text()!=output: raise SystemExit("Ponder source checkpoint drift")
    if args.write_checkpoint: OUT.write_text(output)
    if args.ir: args.ir.write_text(json.dumps(ir,ensure_ascii=False,indent=2)+"\n")
    if not args.check and not args.write_checkpoint: sys.stdout.write(output)


if __name__=="__main__": main()
