#!/usr/bin/env python3
"""Таблица настроек Create → src/cfg/table.rs.

Читает исходники Create (MIT, ветка mc1.21.1/dev): infrastructure/config/C*.java и нагрузки блоков из
AllBlocks.java / BuilderTransformers.java.

    python3 -I tools/gen_config.py ПАПКА_ИСХОДНИКОВ [--check]

Папка — обычный или частичный git-клон Create: файлы берутся через `git show HEAD:…`.
"""
import re, subprocess, sys, pathlib

OUT = pathlib.Path(__file__).resolve().parent.parent / "src/cfg/table.rs"
BASE = "src/main/java/com/simibubi/create/"
args = [a for a in sys.argv[1:] if not a.startswith("--")]
if not args:
    sys.exit(__doc__)
ROOT = args[0]


def src(path):
    return subprocess.run(["git", "-C", ROOT, "show", f"HEAD:{BASE}{path}"], check=True, capture_output=True, text=True).stdout


def strip(java):
    return re.sub(r"(?ms)^\s*//.*?$|/\*.*?\*/", "", java)


def split(s):
    """Аргументы вызова: запятые вне скобок и строк."""
    out, depth, cur, q = [], 0, "", False
    for i, c in enumerate(s):
        if c == '"' and s[i - 1 : i] != "\\":
            q = not q
        if not q:
            if c in "([{":
                depth += 1
            elif c in ")]}":
                depth -= 1
            elif c == "," and depth == 0:
                out.append(cur.strip())
                cur = ""
                continue
        cur += c
    return out + [cur.strip()] if cur.strip() else out


def comments(java):
    out = {}
    for name, body in re.findall(r"static String(?:\[\])? (\w+)\s*=\s*(.*?);\n", java, re.S):
        body = body.replace("ConfigAnnotations.IntDisplay.HEX.asComment()", '"[@cui:IntDisplay:#]"')
        out[name] = re.findall(r'"((?:[^"\\]|\\.)*)"', body)
    return out


INT = {"Integer.MIN_VALUE": -(2**31), "Integer.MAX_VALUE": 2**31 - 1}


def num(s):
    s = s.strip()
    if s in INT:
        return INT[s]
    s = s.replace("_", "")
    if s.startswith("0x"):
        v = int(s, 16)
        return v - 2**32 if v >= 2**31 else v
    return float(s.rstrip("fF")) if re.search(r"[.fF]", s) else int(s)


ENUMS = {}
specs, groups = [], []


def walk(cls, path, depth=0):
    """`depth` — счётчик `ConfigBase.depth`: `group(d)` снимает столько уровней, на сколько он больше d."""
    java = strip(src(f"infrastructure/config/{cls}.java"))
    text = comments(java)
    for name, body in re.findall(r"enum (\w+) \{\s*([\w,\s]+?)\s*[;}]", java):
        ENUMS[name] = [v.strip() for v in body.split(",") if v.strip()]

    def comment(parts):
        out = []
        for p in parts:
            if p.startswith("Comments."):
                out += text[p[9:]]
            elif p.startswith('"'):
                out.append(p.strip('"'))
        return out

    here = list(path)

    def push(d, name, note):
        nonlocal here, depth
        here = here[: len(here) - max(0, depth - d)] + [name]
        depth = d + 1
        groups.append((list(here), note))

    fields = re.findall(r"public (?:final )?(\w+)(?:<(\w+)>)? \w+\s*=\s*(\w+)\((.*?)\);\n", java, re.S)
    for ty, en, fn, body in fields:
        a = split(re.sub(r"\s+", " ", body))
        if fn == "group":
            push(int(a[0]), a[1].strip('"'), comment(a[2:]))
        elif fn == "nested":
            cls2 = a[1].split("::")[0]
            push(int(a[0]), NAMES[cls2], comment(a[2:]))
            if cls2 != "CStress":
                walk(cls2, here, int(a[0]))
            else:
                stress(here)
        else:
            i = next(i for i, x in enumerate(a) if x.startswith('"'))
            key, vals, note = a[i].strip('"'), a[:i], comment(a[i + 1 :])
            if fn == "b":
                specs.append((here + [key], "Bool", vals[0] == "true", None, None, note))
            elif fn in "if":
                v = [num(x) for x in vals]
                lo = v[1] if len(v) > 1 else None
                hi = v[2] if len(v) > 2 else None
                if fn == "i":
                    specs.append((here + [key], "Int", v[0], INT["Integer.MIN_VALUE"] if lo is None else lo, INT["Integer.MAX_VALUE"] if hi is None else hi, note))
                else:
                    specs.append((here + [key], "Float", float(v[0]), lo, hi, note))
            elif fn == "e":
                enum, default = vals[0].split(".")
                options = ENUMS.get(enum) or enum_of(enum)
                specs.append((here + [key], "Enum", options.index(default), options, None, note))
            else:
                raise SystemExit(f"{cls}: неизвестное поле {fn}({body})")


def enum_of(name):
    files = subprocess.run(["git", "-C", ROOT, "grep", "-lE", rf"enum {name}\b", "HEAD", "--", "*.java"], capture_output=True, text=True).stdout.split()
    java = strip(src(files[0].split(":", 1)[1][len(BASE):]))
    body = java[re.search(rf"enum {name}\b[^{{]*\{{", java).end():]
    while (cut := re.sub(r"\([^()]*\)", "", body)) != body:
        body = cut
    ENUMS[name] = re.findall(r"(?:^|,)\s*([A-Z][A-Z_]*)", re.split("[;}]", body)[0])
    return ENUMS[name]


def stress(at):
    java = strip(src("AllBlocks.java"))
    lib = strip(src("foundation/data/BuilderTransformers.java"))
    inside = {}
    for name, body in re.findall(r"> (\w+)\([^)]*\) \{(.*?)\n\t\}", lib, re.S):
        if m := re.search(r"CStress\.(setImpact|setCapacity|setNoImpact)\(([\d.]*)\)", body):
            inside[name] = m.groups()
    out = {"impact": {}, "capacity": {}}
    for chunk in re.split(r"\.block\(\"", java)[1:]:
        block = chunk.split('"', 1)[0]
        found = re.findall(r"CStress\.(setImpact|setCapacity|setNoImpact)\(([\d.]*)\)", chunk)
        found += [inside[t] for t in re.findall(r"BuilderTransformers\.(\w+)\(", chunk) if t in inside]
        for how, v in found:
            out["capacity" if how == "setCapacity" else "impact"][block] = float(v or 0)
    note = comments(strip(src("infrastructure/config/CStress.java")))
    for part, values in out.items():
        # `builder.push("stressValues.v2")` делит имя по точке.
        groups.append((at + [part], note["su"] + note[part]))
        for block, v in sorted(values.items()):
            specs.append((at + [part, block], "Stress", v, None, None, None))


NAMES = {}
for f in subprocess.run(["git", "-C", ROOT, "ls-tree", "--name-only", f"HEAD:{BASE}infrastructure/config"], check=True, capture_output=True, text=True).stdout.split():
    java = src(f"infrastructure/config/{f}")
    if m := re.search(r"String getName\(\) \{\s*return \"([^\"]+)\"( \+ VERSION)?;", java):
        NAMES[f[:-5]] = m.group(1) + ("2" if m.group(2) else "")

kinds = []
for cls, kind in (("CClient", "Client"), ("CCommon", "Common"), ("CServer", "Server")):
    s0, g0 = len(specs), len(groups)
    walk(cls, [])
    kinds.append((kind, s0, len(specs), g0, len(groups)))


def rs(v):
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'


def arr(l):
    return "&[" + ", ".join(rs(x) for x in l) + "]"


def kind_of(i, col):
    return next(k[0] for k in kinds if k[col] <= i < k[col + 1])


o = ["// Создано tools/gen_config.py из исходников Create 6.0.10 (MIT). Руками не править.", "use super::{Bool, Enum, Float, Group, Int, Kind, Spec, Type};", "use std::sync::atomic::AtomicU32;", ""]
names = set()
for i, (path, ty, d, lo, hi, note) in enumerate(specs):
    if ty == "Stress":
        continue
    name = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "_", path[-1]).upper()
    assert name not in names, name
    names.add(name)
    o.append(f"/// {'.'.join(path)}")
    o.append(f"pub(crate) const {name}: {ty} = {ty}({i});")
o += ["", f"pub(crate) static VALUES: [AtomicU32; {len(specs)}] = ["]
for path, ty, d, *_ in specs:
    bits = f"{'%r' % d}f32.to_bits()" if ty in ("Float", "Stress") else str(int(d) & 0xFFFFFFFF)
    o.append(f"    AtomicU32::new({bits}),")
o += ["];", "", "pub(crate) static SPECS: &[Spec] = &["]
for i, (path, ty, d, lo, hi, note) in enumerate(specs):
    if ty == "Bool":
        t = f"Type::Bool({str(d).lower()})"
    elif ty == "Int":
        t = f"Type::Int({d}, {lo}, {hi})"
    elif ty == "Float":
        t = f"Type::Float({d!r}, {float(lo or 0)!r}, {'f32::MAX' if hi is None else repr(float(hi))})"
    elif ty == "Enum":
        t = f"Type::Enum({d}, {arr(lo)})"
    else:
        t = f"Type::Stress({d!r})"
    dotted = [p for x in path for p in x.split(".")]
    o.append(f"    Spec {{ kind: Kind::{kind_of(i, 1)}, path: {arr(dotted)}, ty: {t}, comment: {arr(note or [])} }},")
o += ["];", "", "pub(crate) static GROUPS: &[Group] = &["]
for i, (path, note) in enumerate(groups):
    dotted = [p for x in path for p in x.split(".")]
    o.append(f"    Group {{ kind: Kind::{kind_of(i, 3)}, path: {arr(dotted)}, comment: {arr(note)} }},")
o += ["];", ""]
text = "\n".join(o)
if "--check" in sys.argv:
    ok = OUT.exists() and OUT.read_text() == text
    print("ok" if ok else "расходится")
    sys.exit(not ok)
OUT.write_text(text)
print(len(specs), "настроек,", len(groups), "групп")
