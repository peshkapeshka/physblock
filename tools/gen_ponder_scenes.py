#!/usr/bin/env python3
"""Compile Create's Ponder storyboards (MIT) into the scene files this mod plays.

usage: gen_ponder_scenes.py IR.json CREATE_SOURCE_DIR CREATE.jar [--check]
IR.json comes from `java PonderSourceIr.java sources.zip 'Class::*' ...` (it only parses).

Every statement is evaluated in order against a recording SceneBuilder. Anything the evaluator
does not know stops the build: a scene never silently loses an instruction. Texts and
templates are not written here, they are resolved at playback from Create's own jar.
"""
import gzip, io, json, re, struct, sys, zipfile, collections
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'assets/physblock/ponder'


class Unknown(Exception):
    pass


# ---------------------------------------------------------------- NBT (sizes and blocks only)
def nbt(data):
    f = io.BytesIO(gzip.decompress(data) if data[:2] == b'\x1f\x8b' else data)
    r = lambda fmt: struct.unpack('>' + fmt, f.read(struct.calcsize(fmt)))[0]

    def text():
        return f.read(r('H')).decode('utf8', 'replace')

    def value(t):
        if t in (1, 2, 3, 4, 5, 6):
            return r('bhiqfd'[t - 1])
        if t == 7:
            return list(f.read(r('i')))
        if t == 8:
            return text()
        if t == 9:
            k, n = r('b'), r('i')
            return [value(k) for _ in range(n)]
        if t == 10:
            out = {}
            while (k := r('b')):
                name = text()
                out[name] = value(k)
            return out
        if t in (11, 12):
            return [r('iq'[t - 11]) for _ in range(r('i'))]
        raise Unknown(f'nbt {t}')
    t = r('b')
    text()
    return value(t)


# ---------------------------------------------------------------- Java values
DIRS = dict(DOWN=(0, -1, 0), UP=(0, 1, 0), NORTH=(0, 0, -1), SOUTH=(0, 0, 1), WEST=(-1, 0, 0), EAST=(1, 0, 0))


class Dir:
    def __init__(s, name): s.name = name; s.v = DIRS[name]
    def __eq__(s, o): return isinstance(o, Dir) and o.name == s.name
    def __hash__(s): return hash(s.name)
    def opposite(s): return Dir({v: k for k, v in DIRS.items()}[tuple(-c for c in s.v)])
    def axis(s): return 'XYZ'[[abs(c) for c in s.v].index(1)]


class Pos(tuple):
    """BlockPos / Vec3i"""


class Vec(tuple):
    """Vec3"""


class Sel:
    def __init__(s, cells=None, box=None): s.cells = cells; s.box = box
    def all(s):
        if s.cells is not None: return s.cells
        a, b = s.box
        return {(x, y, z) for x in range(a[0], b[0] + 1) for y in range(a[1], b[1] + 1) for z in range(a[2], b[2] + 1)}
    def add(s, o):
        if s.cells is None: return Sel(set(s.all()) | o.all())
        s.cells |= o.all(); return s
    def sub(s, o):
        if s.cells is None: return Sel(set(s.all()) - o.all())
        s.cells -= o.all(); return s
    def copy(s): return Sel(set(s.cells)) if s.cells is not None else Sel(box=s.box)
    def center(s):
        if s.cells is None: return Vec((a + b + 1) / 2 for a, b in zip(*s.box))
        n = len(s.cells)
        return Vec(sum(c[i] for c in s.cells) / n + .5 for i in range(3)) if n else Vec((0., 0., 0.))
    def json(s):
        if s.cells is None: return [[*s.box[0], *s.box[1]]]
        left, out = set(s.cells), []
        while left:
            a = min(left); b = list(a)
            for i in (0, 2, 1):
                while True:
                    c = list(b); c[i] += 1
                    slab = {tuple(c[i] if j == i else p[j] for j in range(3)) for p in cube(a, b)}
                    if not slab <= left: break
                    b = c
            left -= cube(a, b); out.append([*a, *b])
        return out


def cube(a, b):
    return {(x, y, z) for x in range(a[0], b[0] + 1) for y in range(a[1], b[1] + 1) for z in range(a[2], b[2] + 1)}


class Static:
    def __init__(s, path): s.path = path
    def __eq__(s, o): return isinstance(o, Static) and s.path == o.path
    def __hash__(s): return hash(s.path)
    def __repr__(s): return f'<{s.path}>'


class Stack:
    def __init__(s, id, count=1, extra=None): s.id = id; s.count = count; s.extra = dict(extra or {})
    def copy(s): return Stack(s.id, s.count, s.extra)
    def json(s):
        if s.id == 'minecraft:air' or not s.count: return ''
        if s.count == 1 and not s.extra: return s.id
        return {'id': s.id, 'count': s.count, **s.extra}


class Fluid:
    def __init__(s, id, n): s.id = id; s.n = n


class State:
    def __init__(s, id, props=()): s.id = id; s.props = dict(props)
    def json(s): return s.id + ('[' + ','.join(f'{k}={v}' for k, v in sorted(s.props.items())) + ']' if s.props else '')


class StateFn:
    """The argument of a UnaryOperator<BlockState>, recording what is done to it."""
    def __init__(s, ops=()): s.ops = list(ops)


class PropOf:
    def __init__(s, prop, add=0, opposite=False): s.prop = prop; s.add = add; s.opposite = opposite


class Link:
    n = 0
    def __init__(s, name=None): s.name = name


class Lambda:
    def __init__(s, params, body, env): s.params = params; s.body = body; s.env = env


class Rec:
    """An unknown Java object handed to a callback: remembers the chain of calls made on it."""
    def __init__(s, log, path=''): s.log = log; s.path = path


class Obj(dict):
    pass


class Return(Exception):
    def __init__(s, v): s.v = v


class Skip(Exception):
    pass


class Break(Exception):
    pass


class Env:
    def __init__(s, up=None): s.up = up; s.v = {}
    def find(s, k):
        while s is not None:
            if k in s.v: return s
            s = s.up


def lerpable(x): return isinstance(x, (int, float)) and not isinstance(x, bool)


# Property constants whose field name is not the property id.
PROPS = {'BlockStateProperties.HORIZONTAL_AXIS': 'axis', 'SHAPE': 'shape', 'AxisPipeBlock.AXIS': 'axis',
         'StickerBlock.EXTENDED': 'extended', 'LinearChassisBlock.STICKY_TOP': 'sticky_top'}
NUMBERS = lambda n: [str(i) for i in range(n)]
# Порядок значений — порядок `Property.getPossibleValues`.
CYCLES = {'BeltFunnelBlock.SHAPE': ['retracted', 'extended', 'pushing', 'pulling'],
          'MechanicalCrafterBlock.POINTING': ['up', 'left', 'down', 'right'],
          'SequencedGearshiftBlock.STATE': NUMBERS(6), 'ThresholdSwitchBlock.LEVEL': NUMBERS(6),
          'NixieTubeBlock.FACING': ['north', 'south', 'west', 'east'], 'RedStoneWireBlock.POWER': NUMBERS(16),
          'WhistleExtenderBlock.SHAPE': ['single', 'double', 'double_connected'], 'WhistleBlock.SIZE': ['small', 'medium', 'large'],
          'BlazeBurnerBlock.HEAT_LEVEL': ['none', 'smouldering', 'fading', 'kindled', 'seething'],
          'SignalBlock.TYPE': ['entry_signal', 'cross_signal']}


class Compiler:
    ns = 'create'

    def __init__(s, ir, names, jar, lang):
        s.ir, s.names, s.jar, s.lang = ir, names, jar, lang

    # ------------------------------------------------ one storyboard
    def scene(s, method, template):
        s.ops = []; s.links = 0; s.text = 0; s.title = None; s.offset = None
        s.scale = 1.; s.y = 0.; s.shadow = True; s.rand = 12345; s.cls = method.split('::')[0]
        s.nbt = nbt(s.jar.read(f'assets/{s.ns}/ponder/' + template + '.nbt'))
        s.size = s.nbt['size']
        s.plate = [0, 0, s.size[0]]
        b, u = Rec([], 'scene'), Static('util')
        s.scene_rec = b
        s.invoke(method.split('::')[0], method.split('::')[1], [b, u])
        return {'id': s.title, 'template': f'{s.ns}:ponder/' + template + '.nbt', 'plate': s.plate,
                **({'scale': s.scale} if s.scale != 1 else {}), **({'y': s.y} if s.y else {}),
                **({} if s.shadow else {'shadow': False}), 'steps': s.ops}

    def link(s, v=None):
        s.links += 1
        return Link(s.links)

    def emit(s, do, **kw):
        op = {'do': do, **{k: s.enc(v) for k, v in kw.items() if v is not None}}
        s.ops.append(op)
        return op

    def enc(s, v):
        if isinstance(v, (Sel, Stack, State)): return v.json()
        if isinstance(v, Link): return v.name
        if isinstance(v, Dir): return v.name.lower()
        if isinstance(v, (Pos, Vec, tuple, list)): return [s.enc(x) for x in v]
        if isinstance(v, float):
            v = round(v, 5)
            return int(v) if v == int(v) else v
        if isinstance(v, (Static, Rec, Lambda, Fluid, PropOf)): raise Unknown(f'cannot write {v} {getattr(v,"path","")}')
        return v

    # ------------------------------------------------ statements
    def invoke(s, cls, name, args, this=None):
        m = s.ir.get(f'{cls}::{name}/{len(args)}')
        if not m: raise Unknown(f'no method {cls}::{name}/{len(args)}')
        e = Env()
        for p, a in zip(m['parameters'], args): e.v[p['name']] = a
        old, s.cls = s.cls, cls
        try:
            s.run(m['body'], e)
        except Return as r:
            return r.v
        finally:
            s.cls = old

    def run(s, n, e):
        k = n['kind']
        try:
            s.step(k, n, e)
        except Unknown as x:
            if not getattr(x, 'line', None): x.line = n['line']; x.args = (f"{s.cls}:{n['line']}: {x.args[0]}",)
            raise

    def step(s, k, n, e):
        if k == 'BLOCK':
            inner = Env(e)
            for c in n['body']: s.run(c, inner)
        elif k == 'VARIABLE':
            v = s.ev(n['init'], e) if n['init'] else None
            if n['type'] in ('float', 'double', 'Float', 'Double') and lerpable(v): v = float(v)
            e.v[n['name']] = v
        elif k == 'EXPRESSION_STATEMENT':
            s.ev(n['expr'], e)
        elif k == 'IF':
            c = s.ev(n['cond'], e)
            if type(c) is not bool: raise Unknown(f'condition {c!r}')
            b = n['then'] if c else n['else']
            if b: s.run(b, Env(e))
        elif k == 'FOR_LOOP':
            loop = Env(e)
            for c in n['init']: s.run(c, loop)
            for _ in range(4096):
                if s.ev(n['cond'], loop) is not True: break
                try: s.run(n['body'], Env(loop))
                except Skip: pass
                except Break: break
                for c in n['update']: s.run(c, loop)
            else: raise Unknown('endless loop')
        elif k == 'ENHANCED_FOR_LOOP':
            items = s.ev(n['items'], e)
            if isinstance(items, Sel): items = sorted(Pos(c) for c in items.all())
            if not isinstance(items, list): raise Unknown(f'iterate {items!r}')
            for x in items:
                loop = Env(e); loop.v[n['var']['name']] = x
                try: s.run(n['body'], loop)
                except Skip: pass
                except Break: break
        elif k == 'RETURN': raise Return(s.ev(n['expr'], e) if n.get('expr') else None)
        elif k == 'CONTINUE': raise Skip()
        elif k == 'BREAK': raise Break()
        else: raise Unknown(f'statement {k} {n.get("opaque")}')

    # ------------------------------------------------ expressions
    def ev(s, n, e):
        k = n['kind']
        if k.endswith('_LITERAL'):
            v = n.get('value')
            return float(v) if k in ('FLOAT_LITERAL', 'DOUBLE_LITERAL') else v
        if k == 'IDENTIFIER':
            f = e.find(n['name'])
            if f: return f.v[n['name']]
            if n['name'][0].isupper(): return Static(n['name'])
            raise Unknown('name ' + n['name'])
        if k == 'PARENTHESIZED': return s.ev(n['expr'], e)
        if k == 'TYPE_CAST':
            v = s.ev(n['expr'], e)
            if n['type'] == 'int': return int(v)
            if n['type'] in ('float', 'double'): return float(v)
            return v
        if k == 'CONDITIONAL_EXPRESSION':
            c = s.ev(n['cond'], e)
            if type(c) is not bool:
                if isinstance(c, tuple) and c[0] == 'has':  # s.hasProperty(P) ? s.setValue(P, x) : s
                    v = s.ev(n['then'], e)
                    return StateFn([('if', c[1], v.ops)])
                raise Unknown(f'condition {c!r}')
            return s.ev(n['then'] if c else n['else'], e)
        if k == 'LAMBDA_EXPRESSION': return Lambda([p['name'] for p in n['params']], n['body'], e)
        if k == 'MEMBER_REFERENCE': return Static('ref:' + n['opaque'])
        if k == 'UNARY_MINUS': return -s.ev(n['expr'], e)
        if k == 'LOGICAL_COMPLEMENT': return not s.ev(n['expr'], e)
        if k in ('POSTFIX_INCREMENT', 'POSTFIX_DECREMENT', 'PREFIX_INCREMENT', 'PREFIX_DECREMENT'):
            f = e.find(n['expr']['name']); old = f.v[n['expr']['name']]
            new = f.v[n['expr']['name']] = old + (1 if 'INC' in k else -1)
            return old if 'POST' in k else new
        if k == 'ASSIGNMENT':
            v = s.ev(n['expr'], e); t = n['to']
            if t['kind'] == 'IDENTIFIER':
                f = e.find(t['name'])
                if isinstance(f.v[t['name']], float) and lerpable(v): v = float(v)
                f.v[t['name']] = v
            elif t['kind'] == 'MEMBER_SELECT':
                r = s.ev(t['recv'], e)
                if isinstance(r, Rec): r.log.append((r.path + '.' + t['member'] + '=', [v]))
                elif isinstance(r, Obj): r[t['member']] = v
                else: raise Unknown(f'assign to {r!r}.{t["member"]}')
            elif t['kind'] == 'ARRAY_ACCESS': s.ev(t['expr'], e)[s.ev(t['index'], e)] = v
            else: raise Unknown('assign ' + t['kind'])
            return v
        if k.endswith('_ASSIGNMENT'):
            f = e.find(n['to']['name']); a, b = f.v[n['to']['name']], s.ev(n['expr'], e)
            f.v[n['to']['name']] = s.math(k[:-11], a, b)
            return f.v[n['to']['name']]
        if k == 'XOR': return s.ev(n['left'], e) ^ s.ev(n['right'], e)
        if k == 'CONDITIONAL_AND': return s.ev(n['left'], e) and s.ev(n['right'], e)
        if k == 'CONDITIONAL_OR': return s.ev(n['left'], e) or s.ev(n['right'], e)
        if 'left' in n: return s.math(k, s.ev(n['left'], e), s.ev(n['right'], e))
        if k == 'NEW_ARRAY':
            if n['init'] is not None: return [s.ev(x, e) for x in n['init']]
            return [None] * s.ev(n['dimensions'][0], e)
        if k == 'ARRAY_ACCESS': return s.ev(n['expr'], e)[s.ev(n['index'], e)]
        if k == 'MEMBER_SELECT': return s.field(s.ev(n['recv'], e), n['member'])
        if k == 'NEW_CLASS': return s.new(n['type'], [s.ev(a, e) for a in n['args']])
        if k == 'METHOD_INVOCATION':
            args = [s.ev(a, e) for a in n['args']]
            c = n['callee']
            if c['kind'] == 'IDENTIFIER': return s.local(c['name'], args)
            r = s.ev(c['recv'], e)
            return s.call(r, c['member'], args)
        raise Unknown(f'expression {k} {n.get("opaque")}')

    def math(s, k, a, b):
        if k == 'EQUAL_TO': return (a is b) if None in (a, b) or isinstance(a, Rec) or isinstance(b, Rec) else a == b
        if k == 'NOT_EQUAL_TO': return not s.math('EQUAL_TO', a, b)
        if k == 'PLUS' and (isinstance(a, str) or isinstance(b, str)): return str(a) + str(b)
        if isinstance(a, PropOf) and k in ('MINUS', 'PLUS'): return PropOf(a.prop, a.add + (b if k == 'PLUS' else -b))
        if not (lerpable(a) and lerpable(b)): raise Unknown(f'{k} of {a!r} {getattr(a,"path","")} and {b!r}')
        whole = isinstance(a, int) and isinstance(b, int)
        if k == 'DIVIDE': return int(a / b) if whole else a / b
        if k == 'REMAINDER': return a - b * int(a / b)
        return {'PLUS': lambda: a + b, 'MINUS': lambda: a - b, 'MULTIPLY': lambda: a * b,
                'LESS_THAN': lambda: a < b, 'LESS_THAN_EQUAL': lambda: a <= b, 'GREATER_THAN': lambda: a > b,
                'GREATER_THAN_EQUAL': lambda: a >= b}[k]()

    def local(s, name, args):
        if name == 'boxTransfer': s.emit('machine', at=args[1], call='chain_pass', to=args[0]); return None
        if f'{s.cls}::{name}/{len(args)}' in s.ir: return s.invoke(s.cls, name, args)
        raise Unknown(f'local call {name}/{len(args)}')

    def field(s, r, m):
        if isinstance(r, Static):
            p = r.path + '.' + m
            if m in DIRS and r.path == 'Direction': return Dir(m)
            return {'Vec3.ZERO': Vec((0., 0., 0.)), 'BlockPos.ZERO': Pos((0, 0, 0)), 'Iterate.trueAndFalse': [True, False],
                    'Iterate.zeroAndOne': [0, 1], 'Iterate.positiveAndNegative': [1, -1],
                    'Iterate.directions': [Dir(d) for d in DIRS],
                    'Iterate.horizontalDirections': [Dir(d) for d in ('NORTH', 'EAST', 'SOUTH', 'WEST')],
                    'ItemStack.EMPTY': Stack('minecraft:air'), 'PackagerBlockEntity.CYCLE': 20,
                    'CommonComponents.EMPTY': ''}.get(p, Static(p))
        if isinstance(r, (Pos, Vec)) and m in 'xyz': return r['xyz'.index(m)]
        if isinstance(r, Sel): raise Unknown('field of selection ' + m)
        if isinstance(r, list) and m == 'length': return len(r)
        if isinstance(r, Rec): return Rec(r.log, r.path + '.' + m)
        if isinstance(r, Obj) and m in r: return r[m]
        raise Unknown(f'field {r!r}.{m}')

    def new(s, t, a):
        if t == 'CreateSceneBuilder': return a[0]
        if t == 'ItemStack':
            i = a[0]
            return Stack(s.item(i), a[1] if len(a) > 1 else 1)
        if t == 'AABB':
            if len(a) == 1: return Obj(lo=Vec(map(float, a[0])), hi=Vec(float(c + 1) for c in a[0]))
            lo, hi = (a[0], a[1]) if len(a) == 2 else (a[:3], a[3:])
            return Obj(lo=Vec(min(p, q) + 0. for p, q in zip(lo, hi)), hi=Vec(max(p, q) + 0. for p, q in zip(lo, hi)))
        if t == 'Object': s.links += 1; return Link(f'slot{s.links}')
        if t == 'FluidStack': return Fluid(s.fluid(a[0]), a[1])
        if t == 'FactoryPanelPosition': return ('panel', a[0], a[1])
        if t in ('ArrayList<>', 'LinkedList<>'): return []
        if t == 'MutableObject<>': return Obj(value=a[0] if a else None)
        if t == 'Vec3': return Vec(map(float, a))
        if t == 'BlockPos': return Pos(a[0] if len(a) == 1 else a)
        if t == 'Vec3i': return Pos(a)
        if t == 'WiFiParticle.Data': return {'type': 'create:wifi'}
        if t == 'BlockParticleOption': return {'type': 'minecraft:block', 'state': a[1].json()}
        if t == 'ItemParticleOption': return {'type': 'minecraft:item', 'item': a[1].json()}
        if t == 'TransportedItemStack': return a[0]
        if t == 'BigItemStack': return a[0]
        if t in ('Mutable', 'AutoRequestData.Mutable'): return Obj()
        if t.startswith('ElementLinkImpl'): return s.link()
        if t == 'ChainConveyorParrotElement': return Obj(kind='conveyor_parrot', at=a[0], pose=a[1])
        if t == 'CreateParrotInstruction': return Obj(kind='show_parrot', ticks=a[0], side=a[1], el=a[2])
        if t == 'PackageEntity': return Obj(type='create:package', at=Vec(map(float, a[1:])))
        raise Unknown(f'new {t}/{len(a)}')

    # ------------------------------------------------ registry names
    def item(s, v):
        if isinstance(v, Stack): return v.id
        if isinstance(v, State): return v.id
        if isinstance(v, Static):
            c, _, f = v.path.rpartition('.')
            if c in ('Items', 'Blocks'): return 'minecraft:' + f.lower()
            if c in ('AllBlocks', 'AllItems') and f in s.names: return 'create:' + s.names[f]
        raise Unknown(f'item {v!r}')

    def fluid(s, v):
        p = v.path if isinstance(v, Static) else v
        return {'Fluids.WATER': 'minecraft:water', 'Fluids.LAVA': 'minecraft:lava', 'Fluids.FLOWING_LAVA': 'minecraft:lava',
                'NeoForgeMod.MILK': 'create:milk', 'AllFluids.CHOCOLATE': 'create:chocolate', 'AllFluids.HONEY': 'create:honey'}[p]

    def prop(s, v):
        if not isinstance(v, Static): raise Unknown(f'property {v!r}')
        if v.path in PROPS: return PROPS[v.path]
        name = v.path.rpartition('.')[2]
        if name.isupper() or '_' in name: return name.lower()
        raise Unknown('property ' + v.path)

    def value(s, v):
        if isinstance(v, bool): return str(v).lower()
        if isinstance(v, (int, str)): return str(v).lower()
        if isinstance(v, Dir): return v.name.lower()
        if isinstance(v, Static): return v.path.rpartition('.')[2].lower()
        if isinstance(v, PropOf): return v
        raise Unknown(f'property value {v!r}')

    def state_fn(s, f):
        """UnaryOperator<BlockState> -> the fields of a `state` step."""
        r = s.apply(f, [StateFn()])
        if isinstance(r, State):  # a whole new state, perhaps copying properties
            copy = [k for k, v in r.props.items() if isinstance(v, PropOf)]
            for k in copy:
                if r.props[k].prop != k: raise Unknown('copied property under another name')
                del r.props[k]
            return {'state': r.json(), **({'keep': copy} if copy else {})}
        out = {}
        for op in r.ops:
            only = None
            if op[0] == 'if':
                only = op[1]
                if len(op[2]) != 1: raise Unknown('conditional state change')
                op = op[2][0]
            if op[0] == 'cycle': out.setdefault('cycle', {})[op[1]] = op[2]
            elif isinstance(op[2], PropOf):
                if op[2].opposite: out.setdefault('flip', []).append(op[1])
                else: out.setdefault('add', {})[op[1]] = op[2].add
            else: out.setdefault('set', {})[op[1]] = op[2]
            if only and only != op[1]: raise Unknown('conditional state change')
        return out

    def apply(s, f, args):
        if isinstance(f, Lambda):
            e = Env(f.env)
            e.v.update(zip(f.params, args))
            if f.body['kind'] == 'BLOCK':
                try: s.run(f.body, e)
                except Return as r: return r.v
                return None
            return s.ev(f.body, e)
        raise Unknown(f'apply {f!r}')

    # ------------------------------------------------ calls
    def call(s, r, m, a):
        for f in (s.on_scene, s.on_util, s.on_value, s.on_static):
            v = f(r, m, a)
            if v is not NotImplemented: return v
        if isinstance(r, Rec):
            r.log.append((r.path + '.' + m, a))
            return Rec(r.log, r.path + '.' + m + '()')
        raise Unknown(f'call {r!r}.{m}/{len(a)} {a!r}')

    def on_util(s, r, m, a):
        if not isinstance(r, Static) or not r.path.startswith('util'): return NotImplemented
        if r.path == 'util' and m in ('select', 'vector', 'grid'): return Static('util.' + m)
        if r.path == 'util.grid':
            if m == 'at': return Pos(a)
            if m == 'zero': return Pos((0, 0, 0))
        if r.path == 'util.vector':
            if m == 'of': return Vec(map(float, a))
            p = a[0] if isinstance(a[0], tuple) else tuple(a[:3])
            c = [q + .5 for q in p]
            if m == 'centerOf': return Vec(c)
            if m == 'topOf': c[1] += .5; return Vec(c)
            if m == 'blockSurface':
                k = .5 + (a[2] if len(a) > 2 else 0)
                return Vec(q + d * k for q, d in zip(c, a[1].v))
        if r.path == 'util.select':
            X, Y, Z = s.size
            box = lambda p, q: Sel(box=(tuple(map(min, p, q)), tuple(map(max, p, q))))
            if m == 'everywhere': return box((0, 0, 0), (X - 1, Y - 1, Z - 1))
            if m == 'position': p = a[0] if len(a) == 1 else tuple(a); return box(p, p)
            if m == 'fromTo': return box(a[0], a[1]) if len(a) == 2 else box(a[:3], a[3:])
            if m == 'column': return box((a[0], 1, a[1]), (a[0], 1 + Y, a[1]))
            if m == 'cuboid': return box(a[0], tuple(p + q for p, q in zip(a[0], a[1])))
            if m in ('layer', 'layersFrom', 'layers'):
                h = 1 if m == 'layer' else Y - a[0] if m == 'layersFrom' else a[1]
                return box((0, a[0], 0), (X - 1, a[0] + min(Y - a[0], h) - 1, Z - 1))
        raise Unknown(f'{r.path}.{m}')

    def on_static(s, r, m, a):
        if not isinstance(r, Static): return NotImplemented
        p = r.path
        if p in {k.split('::')[0] for k in s.ir}: return s.invoke(p, m, a)
        full = p + '.' + m
        head = p.split('.')[0]
        if head == 'AllFluids' and m in ('get', 'getSource'): return r
        if p == 'NeoForgeMod.MILK' and m == 'get': return r
        if head in ('AllBlocks', 'AllItems'):
            if m in ('asStack', 'getDefaultInstance'): return Stack(s.item(r), a[0] if a else 1)
            if m in ('asItem', 'get') and not a: return r
            if m in ('getDefaultState', 'defaultBlockState'): return State(s.item(r))
            if p.endswith('.DYED_VALVE_HANDLES') and m == 'get':
                return State('create:' + a[0].path.rpartition('.')[2].lower() + '_valve_handle')
            if m == 'get' and len(a) == 1: return Static('dyed:' + p + ':' + a[0].path.rpartition('.')[2].lower())
        if p.startswith('dyed:'):
            _, name, colour = p.split(':')
            id = {'AllBlocks.SEATS': '_seat', 'AllBlocks.TABLE_CLOTHS': '_table_cloth', 'AllBlocks.TOOLBOXES': '_toolbox',
                  'AllBlocks.PACKAGE_POSTBOXES': '_postbox', 'AllBlocks.NIXIE_TUBES': '_nixie_tube', 'AllBlocks.DYED_SAILS': '_sail'}.get(name)
            if id:
                if m == 'asStack': return Stack('create:' + colour + id)
                if m == 'getDefaultState': return State('create:' + colour + id)
        if head == 'Blocks' and m == 'defaultBlockState': return State('minecraft:' + p[7:].lower())
        if head == 'Items' and m == 'getDefaultInstance': return Stack(s.item(r))
        if full in ('Arrays.asList', 'List.of', 'ImmutableList.of', 'Couple.create'): return a[0] if len(a) == 1 and isinstance(a[0], list) else list(a)
        if full == 'Vec3.atLowerCornerOf': return Vec(map(float, a[0].v if isinstance(a[0], Dir) else a[0]))
        if full in ('Vec3.atCenterOf', 'VecHelper.getCenterOf'): return Vec(c + .5 for c in a[0])
        if full == 'VecHelper.offsetRandomly': return Obj(jitter=a[2], base=a[0])
        if full in ('RandomSource.create',): return Obj(kind='random')
        if full == 'Collections.shuffle':
            for i in range(len(a[0]) - 1, 0, -1):
                s.rand = (s.rand * 1103515245 + 12345) % 2 ** 31; j = s.rand % (i + 1)
                a[0][i], a[0][j] = a[0][j], a[0][i]
            return None
        if full == 'Collections.reverse': a[0].reverse(); return None
        if full == 'PackageStyles.getDefaultBox': return Stack('create:cardboard_package_12x12')
        if full == 'PackageItem.containing': return Stack('create:cardboard_package_12x12', 1, {'holds': [x.json() for x in a[0]]})
        if full == 'PackageItem.addAddress': a[0].extra['address'] = a[1]; return None
        if full == 'FluidHelper.copyStackWithAmount': return Fluid(a[0].id, a[1])
        if full == 'FluidHelper.convertToStill': return a[0]
        if full == 'FluidFX.getFluidParticle': return {'type': 'create:fluid_particle', 'fluid': a[0].id}
        if full == 'Component.literal' or full == 'CreateLang.text': return a[0]
        if full in ('Component.translatable', 'CreateLang.translateDirect'): return Obj(kind='lang', key=('create.' if head == 'CreateLang' else '') + a[0])
        if full == 'Component.Serializer.toJson': return a[0]
        if full == 'IntAttached.with': return a[1]
        if full == 'NBTHelper.writeCompoundList': return [x.json() for x in a[0]]
        if full == 'NBTHelper.writeEnum': return s.call(a[0], 'putString', [a[1], a[2].path.rpartition('.')[2]])
        if full == 'SandPaperItem.spawnParticles':
            s.emit('particles', at=a[0], kind={'type': 'minecraft:item', 'item': a[1].json()}, polish=True); return None
        if full == 'ItemHandlerHelper.insertItemStacked': a[0].log.append(('be.manuallyAddedItems.add', [a[1]])); return None
        if full == 'PackageOrderWithCrafts.simple': return a[0]
        if full == 'MechanicalCrafterBlock.getTargetDirection': raise Unknown(full)
        if m == 'values' and not a and p == 'DyeColor': return [Static('DyeColor.' + c) for c in 'WHITE ORANGE MAGENTA LIGHT_BLUE YELLOW LIME PINK GRAY LIGHT_GRAY CYAN PURPLE BLUE BROWN GREEN RED BLACK'.split()]
        if m == 'ordinal': return p.rpartition('.')[2].lower()
        if p == 'BrassTunnelBlock' : raise Unknown(full)
        if m == 'create' and p == 'EntityType.SHEEP': return Obj(type='minecraft:sheep', walkAnimation=Obj(kind='walk'))
        if m == 'create' and p == 'EntityType.BLAZE': return Obj(type='minecraft:blaze')
        if p == 'AllShapes.CASING_13PX' and m == 'get' and a[0].name == 'UP': return Obj(lo=Vec((0., 0., 0.)), hi=Vec((1., 13 / 16, 1.)))
        if p == 'FluidPipeBlock.PROPERTY_BY_DIRECTION' and m == 'values': return [Static('FluidPipeBlock.' + d) for d in DIRS]
        if p == 'AllBlocks.FLUID_PIPE' and m == 'getAxisState':
            return State('create:fluid_pipe', {d.lower(): str(Dir(d).axis() == a[0].path[-1]).lower() for d in DIRS})
        if p == 'ClipboardContent.EMPTY' and m == 'setType': return r
        if head == 'AllFluids' and m == 'getFluidType': return Fluid(s.fluid(r), 1000)
        if full == 'BrassTunnelBlockEntity.getTunnelFilterVec': raise Unknown(full)
        return NotImplemented

    def on_value(s, r, m, a):
        if isinstance(r, Obj):
            if r.get('kind') == 'random': return 0
            if 'lo' in r and m in ('move', 'inflate', 'deflate', 'expandTowards', 'contract'):
                d = [a[0]] * 3 if len(a) == 1 and lerpable(a[0]) else a[0] if len(a) == 1 else a
                lo, hi = r['lo'], r['hi']
                if m == 'move': return Obj(lo=Vec(p + q for p, q in zip(lo, d)), hi=Vec(p + q for p, q in zip(hi, d)))
                if m in ('inflate', 'deflate'):
                    k = 1 if m == 'inflate' else -1
                    return Obj(lo=Vec(p - q * k for p, q in zip(lo, d)), hi=Vec(p + q * k for p, q in zip(hi, d)))
                if m == 'expandTowards': return Obj(lo=Vec(p + min(q, 0) for p, q in zip(lo, d)), hi=Vec(p + max(q, 0) for p, q in zip(hi, d)))
                if m == 'contract':
                    return Obj(lo=Vec(p - min(q, 0) for p, q in zip(lo, d)), hi=Vec(p - max(q, 0) for p, q in zip(hi, d)))
            if m == 'setValue' and 'value' in r: r['value'] = a[0]; return None
            if m == 'getValue' and 'value' in r: return r['value']
            if m == 'toImmutable': return r
            if m == 'getCenter' and 'lo' in r: return Vec((p + q) / 2 for p, q in zip(r['lo'], r['hi']))
            if m == 'bounds' and 'lo' in r: return r
            if r.get('kind') == 'walk': return 0
            if r.get('kind') == 'lang' and m == 'getString': return r
            if 'type' in r:
                if m in ('setPos', 'setPosRaw'): r['at'] = Vec(map(float, a)); return None
                if m == 'setColor': r['color'] = a[0].path.rpartition('.')[2].lower(); return None
                if m == 'setYRot': r['yaw'] = a[0]; return None
                if m == 'setDeltaMovement': r['motion'] = a[0]; return None
        if isinstance(r, dict) and r.get('type') and m == 'getType': return r
        if isinstance(r, Dir):
            if m == 'getOpposite': return r.opposite()
            if m == 'getNormal': return Pos(r.v)
            if m == 'getAxis': return Static('Axis.' + r.axis())
            if m == 'getClockWise': return Dir({'NORTH': 'EAST', 'EAST': 'SOUTH', 'SOUTH': 'WEST', 'WEST': 'NORTH'}[r.name])
            if m in ('getStepX', 'getStepY', 'getStepZ'): return r.v['XYZ'.index(m[-1])]
        if isinstance(r, Pos):
            n = {'above': 'UP', 'below': 'DOWN'}.get(m, m.upper())
            if n in DIRS: k = a[0] if a else 1; return Pos(p + q * k for p, q in zip(r, DIRS[n]))
            if m == 'relative': k = a[1] if len(a) > 1 else 1; return Pos(p + q * k for p, q in zip(r, a[0].v))
            if m in ('offset', 'add'): d = a[0] if len(a) == 1 else a; return Pos(p + q for p, q in zip(r, d))
            if m == 'subtract': return Pos(p - q for p, q in zip(r, a[0]))
            if m in ('getX', 'getY', 'getZ'): return r['XYZ'.index(m[-1])]
            if m == 'immutable': return r
        if isinstance(r, Vec):
            d = a[0] if len(a) == 1 else a
            if m == 'add': return Vec(p + q for p, q in zip(r, d))
            if m == 'subtract': return Vec(p - q for p, q in zip(r, d))
            if m == 'scale': return Vec(p * a[0] for p in r)
            if m == 'reverse': return Vec(-p for p in r)
            if m == 'distanceTo': return sum((p - q) ** 2 for p, q in zip(r, a[0])) ** .5
            if m in 'xyz' and not a: return r['xyz'.index(m)]
        if isinstance(r, Sel):
            if m == 'add': return r.add(a[0])
            if m == 'substract': return r.sub(a[0])
            if m == 'copy': return r.copy()
            if m == 'getCenter': return r.center()
            if m == 'forEach':
                for c in sorted(r.all()): s.apply(a[0], [Pos(c)])
                return None
        if isinstance(r, State):
            if m == 'setValue': return State(r.id, {**r.props, s.prop(a[0]): s.value(a[1])})
            if m == 'getBlock' or m == 'getDefaultState': return r
            if m == 'getShape' and r.id == 'create:shaft' and r.props.get('axis') == 'z':
                return Obj(lo=Vec((5 / 16, 5 / 16, 0.)), hi=Vec((11 / 16, 11 / 16, 1.)))
            if m == 'asItem': return Stack(r.id)
        if isinstance(r, StateFn):
            if m == 'setValue': return StateFn(r.ops + [('set', s.prop(a[0]), s.value(a[1]))])
            if m == 'cycle': return StateFn(r.ops + [('cycle', s.prop(a[0]), CYCLES.get(a[0].path, ['false', 'true']))])
            if m == 'getValue': return PropOf(s.prop(a[0]))
            if m == 'hasProperty': return ('has', s.prop(a[0]))
        if isinstance(r, PropOf) and m == 'getOpposite': return PropOf(r.prop, 0, True)
        if isinstance(r, Stack):
            if m == 'copy': return r.copy()
            if m == 'copyWithCount': c = r.copy(); c.count = a[0]; return c
            if m == 'saveOptional': return r
            if m == 'getItem': return Static('item:' + r.id)
            if m == 'isEmpty': return r.id == 'minecraft:air'
            if m == 'serializeNBT': return r
            if m == 'getHoverName': return Obj(kind='lang', key=('block.' if (ROOT / 'data/create/horizon/block' / (r.id[7:] + '.json')).exists() else 'item.') + r.id.replace(':', '.'))
            if m == 'set':
                if a[0].path == 'DataComponents.ENCHANTMENTS' or 'glint' in a[0].path.lower() or 'ENCHANTMENT' in a[0].path: r.extra['glint'] = True; return None
                if a[0].path.startswith('AllDataComponents.CLIPBOARD'): r.extra['clipboard'] = 'written'; return None
        if isinstance(r, Static) and r.path.startswith('item:'): return NotImplemented
        if isinstance(r, Fluid):
            if m == 'getFluid': return Static('fluid:' + r.id)
            if m == 'copy': return Fluid(r.id, r.n)
            if m == 'getFluidType': return r
            if m == 'getBucket': return Stack(r.id + '_bucket')
        if isinstance(r, list):
            if m == 'get': return r[a[0]]
            if m == 'add': r.append(a[0]); return True
            if m == 'size': return len(r)
            if m == 'forEach':
                for x in r: s.apply(a[0], [x])
                return None
            if m == 'getFirst': return r[0]
            if m == 'getSecond': return r[1]
        if isinstance(r, Lambda) and m == 'accept': return s.apply(r, a)
        if isinstance(r, tuple) and r and r[0] == 'panel':
            if m == 'pos': return r[1]
            if m == 'slot': return r[2]
        if isinstance(r, str):
            if m == 'length': return len(r)
            if m == 'getString': return r
            if m == 'append': return r + (a[0] if isinstance(a[0], str) else '')
        return NotImplemented

    # ------------------------------------------------ the scene builder itself
    def on_scene(s, r, m, a):
        if isinstance(r, tuple) and len(r) == 2 and r[0] == 'text': return s.on_text(r, m, a)
        if isinstance(r, tuple) and len(r) == 2 and r[0] == 'input': return s.on_input(r, m, a)
        if not isinstance(r, Rec) or not r.path.startswith('scene'): return NotImplemented
        if r.path == 'scene' and m in ('world', 'overlay', 'effects', 'special', 'debug', 'getScene'): return Rec([], 'scene.' + m)
        if r.path == 'scene.getScene' and m == 'getSceneBuildingUtil': return Static('util')
        if m == 'getHolderLookupProvider': return None
        f = getattr(s, 'x_' + m, None)
        if not f: raise Unknown(f'builder {r.path}.{m}/{len(a)}')
        return f(*a)

    def on_text(s, r, m, a):
        op = r[1]
        if m == 'text':
            s.text += 1; op['text'] = f'text_{s.text}'
            full = f'{s.ns}.ponder.{s.title}.text_{s.text}'
            want = s.lang.get(full)
            if want is None: raise Unknown('no text ' + full)
            if re.sub(r'\W', '', want) != re.sub(r'\W', '', a[0]): raise Unknown(f'{full}: {want!r} is not {a[0]!r}')
            if len(a) > 1: op['args'] = [s.text_arg(x) for x in a[1:]]
        elif m == 'sharedText':
            op['shared'] = a[0]
            if f'{s.ns}.ponder.shared.' + a[0] not in s.lang: raise Unknown('shared text ' + a[0])
        elif m == 'pointAt':
            if a[0] is not None: op['at'] = s.enc(a[0])
        elif m == 'colored': op['color'] = a[0].path.rpartition('.')[2].lower()
        elif m == 'placeNearTarget': op['near'] = True
        elif m == 'independent': op.pop('at', None); op['y'] = a[0] if a else 0
        elif m == 'attachKeyFrame': s.emit('keyframe', late=True)
        else: raise Unknown('text.' + m)
        return r

    def text_arg(s, x):
        if isinstance(x, Obj) and x.get('kind') == 'lang': return {'lang': x['key']}
        return s.enc(x)

    def on_input(s, r, m, a):
        op = r[1]
        if m == 'withItem': op['item'] = s.enc(a[0])
        elif m in ('leftClick', 'rightClick', 'scroll'): op['mouse'] = {'leftClick': 'left', 'rightClick': 'right'}.get(m, m)
        elif m == 'showing': op['icon'] = a[0].path.rpartition('.')[2].lower(); 
        elif m == 'whileSneaking': op['hold'] = 'sneak'
        elif m == 'whileCTRL': op['hold'] = 'ctrl'
        else: raise Unknown('input.' + m)
        return r

    # general
    def x_title(s, id, t):
        s.title = id
        if f'{s.ns}.ponder.{id}.header' not in s.lang: raise Unknown('no title ' + id)
    def x_configureBasePlate(s, x, z, n): s.plate = [x, z, n]
    def x_scaleSceneView(s, f): s.scale = s.enc(float(f))
    def x_removeShadow(s): s.shadow = False
    def x_setSceneOffsetY(s, y): s.y = s.enc(float(y))
    def x_showBasePlate(s):
        x, z, n = s.plate
        s.emit('show', cells=Sel(box=((x, 0, z), (x + n - 1, 0, z + n - 1))), side=Dir('UP'))
    def x_idle(s, n): s.emit('wait', ticks=n)
    def x_idleSeconds(s, n): s.emit('wait', ticks=n * 20)
    def x_markAsFinished(s): s.emit('finish')
    def x_setNextUpEnabled(s, on): s.emit('next_up', on=on)
    def x_rotateCameraY(s, d): s.emit('camera', turn=d)
    def x_addKeyframe(s): s.emit('keyframe')
    def x_addLazyKeyframe(s): s.emit('keyframe', late=True)
    def x_addInstruction(s, f):
        if isinstance(f, Obj) and f.get('kind') == 'show_parrot':
            f['el']['op'] = s.emit('parrot', at=f['el']['at'], pose=s.pose(f['el']['pose']), wrench=True, ticks=f['ticks']); return
        log = []
        if not isinstance(f, Lambda): raise Unknown(f'instruction {f!r}')
        s.apply(f, [Rec(log, '$')])
        for path, a in log:
            if path == '$.getWorld().addParticle': s.emit('particles', at=Vec(a[1:4]), kind=a[0], motion=Vec(map(float, a[4:7])))
            elif path == '$.linkElement': a[0]['op']['as'] = a[1].name
            elif path == '$.getWorld': pass
            else: raise Unknown('instruction ' + path)
    x_enqueueCallback = x_addInstruction

    # effects
    def x_indicateRedstone(s, p): s.emit('dust', at=p, color='ff0000')
    def x_indicateSuccess(s, p): s.emit('dust', at=p, color='80ffaa')
    def x_createRedstoneParticles(s, p, c, n): s.emit('dust', at=p, color=f'{c:06x}', n=n)
    def x_simpleParticleEmitter(s, data, motion): return Obj(kind='emitter', data=data, motion=motion)
    def x_particleEmitterWithinBlockSpace(s, data, motion): return Obj(kind='emitter', data=data, motion=motion, spread=True)
    def x_emitParticles(s, at, em, n, ticks):
        d = em['data']
        if isinstance(d, Static): d = {'type': 'minecraft:' + d.path.rpartition('.')[2].lower()}
        mo = em['motion']; jitter = None
        if isinstance(mo, Obj): jitter, mo = mo['jitter'], mo['base']
        s.emit('particles', at=at, kind=d, motion=mo if any(mo) else None, jitter=jitter, spread=em.get('spread'), n=n if n != 1 else None, ticks=ticks if ticks != 1 else None)
    def x_superGlue(s, p, side, full): s.emit('glue', at=p, side=side, full=full or None)
    def x_rotationSpeedIndicator(s, p): s.emit('rotation', at=p)
    def x_rotationDirectionIndicator(s, p): s.emit('rotation', at=p, direction=True)

    # overlay
    def x_showText(s, n): return ('text', s.emit('text', ticks=n))
    def x_showOutlineWithText(s, sel, n): return ('text', s.emit('text', ticks=n, outline=sel, at=sel.center()))
    def x_showControls(s, at, d, n): return ('input', s.emit('input', at=at, side=d.path.rpartition('.')[2].lower(), ticks=n))
    def colour(s, c): return c.path.rpartition('.')[2].lower()
    def slot(s, v):
        if isinstance(v, Link): return str(v.name)
        if isinstance(v, (int, str)): return str(v)
        if isinstance(v, Static): return v.path
        if isinstance(v, tuple) and v and v[0] == 'panel': return f'{v[1]}{v[2].path}'
        return json.dumps(s.enc(v) if not isinstance(v, Obj) else [s.enc(v['lo']), s.enc(v['hi'])])
    def x_chaseBoundingBoxOutline(s, c, slot, bb, n): s.emit('box', color=s.colour(c), slot=s.slot(slot), lo=bb['lo'], hi=bb['hi'], ticks=n)
    def x_showOutline(s, c, slot, sel, n): s.emit('outline', color=s.colour(c), slot=s.slot(slot), cells=sel, ticks=n)
    def x_showLine(s, c, a, b, n): s.emit('line', color=s.colour(c), a=a, b=b, ticks=n)
    def x_showBigLine(s, c, a, b, n): s.emit('line', color=s.colour(c), a=a, b=b, ticks=n, big=True)
    def value_box(s, at, e, n): s.emit('value_box', at=at, size=Vec(e), ticks=n)
    def x_showCenteredScrollInput(s, p, side, n): s.x_showScrollInput(Vec(c + .5 + d * .5 for c, d in zip(p, side.v)), side, n)
    def x_showScrollInput(s, at, side, n): s.value_box(at, [1 / 16 if d else 1 / 4 for d in side.v], n)
    def x_showRepeaterScrollInput(s, p, n): s.value_box(Vec((p[0] + .5, p[1] + 3 / 16, p[2] + .5)), [1 / 6, 1 / 16, 1 / 6], n)
    def x_showFilterSlotInput(s, at, side, n=None):
        if n is None: return s.value_box(at, [.1] * 3, side)
        s.value_box(Vec(c - d * 3 / 128 for c, d in zip(at, side.v)), [0. if d else 11 / 128 for d in side.v], n)

    # special
    def pose(s, p):
        n = p.path if isinstance(p, Static) else ''
        for k, v in (('FacePointOfInterest', 'poi'), ('FaceCursor', 'cursor'), ('Flappy', 'flap'), ('Dance', 'dance')):
            if k in n: return v
        raise Unknown(f'pose {p!r}')
    def x_createBirb(s, at, pose):
        l = s.link(); s.emit('parrot', at=at, pose=s.pose(pose), **{'as': l}); return l
    def x_birbOnTurntable(s, p):
        l = s.link(); s.emit('parrot', at=Vec(c + .5 for c in p), pose='spin', on=p, **{'as': l}); return l
    def x_birbOnSpinnyShaft(s, p):
        l = s.link(); s.emit('parrot', at=Vec((p[0] + .5, p[1] + 1., p[2] + .5)), pose='spin', on=p, **{'as': l}); return l
    def x_changeBirbPose(s, l, p): s.emit('pose', link=l, pose=s.pose(p))
    def x_conductorBirb(s, l, on): s.emit('conductor', link=l, on=on)
    def x_movePointOfInterest(s, p): s.emit('look', at=p if isinstance(p, Vec) else Vec(c + .5 for c in p))
    def x_moveParrot(s, l, by, n): s.emit('move', link=l, by=by, ticks=n)
    def x_rotateParrot(s, l, x, y, z, n): s.emit('turn', link=l, by=Vec((x, y, z)), ticks=n)
    def x_createCart(s, at, yaw, kind):
        l = s.link(); s.emit('cart', at=at, yaw=yaw or None, kind={'ref:Minecart::new': None, 'ref:MinecartChest::new': 'chest', 'ref:MinecartFurnace::new': 'furnace'}[kind.path], **{'as': l}); return l
    def x_moveCart(s, l, by, n): s.emit('move', link=l, by=by, ticks=n)
    def x_rotateCart(s, l, y, n): s.emit('turn', link=l, by=Vec((0, y, 0)), ticks=n)
    def x_hideElement(s, l, d): s.emit('hide', link=l, side=d)

    # world: sections
    def x_showSection(s, sel, d): s.emit('show', cells=sel, side=d)
    def x_showSectionAndMerge(s, sel, d, l): s.emit('show', cells=sel, side=d, into=l)
    def x_glueBlockOnto(s, p, d, l): s.emit('show', cells=Sel(box=(p, p)), side=d, into=l)
    def x_showIndependentSection(s, sel, d):
        l = s.link(); s.emit('show', cells=sel, side=d, **{'as': l}); return l
    def x_showIndependentSectionImmediately(s, sel):
        l = s.link(); s.emit('show', cells=sel, side=Dir('DOWN'), ticks=0, **{'as': l}); return l
    def x_hideSection(s, sel, d): s.emit('hide', cells=sel, side=d)
    def x_hideIndependentSection(s, l, d): s.emit('hide', link=l, side=d)
    def x_makeSectionIndependent(s, sel):
        l = s.link(); s.emit('detach', cells=sel, **{'as': l}); return l
    def x_rotateSection(s, l, x, y, z, n): s.emit('turn', link=l, by=Vec((x, y, z)), ticks=n)
    def x_moveSection(s, l, by, n): s.emit('move', link=l, by=by, ticks=n)
    def x_configureCenterOfRotation(s, l, at): s.emit('pivot', link=l, at=at)
    def x_configureStabilization(s, l, at): s.emit('steady', link=l, at=at)

    # world: blocks
    def sel1(s, p): return Sel(box=(tuple(p), tuple(p)))
    def x_setBlocks(s, sel, st, dust): s.emit('set', cells=sel, state=st, dust=dust or None)
    def x_setBlock(s, p, st, dust): s.x_setBlocks(s.sel1(p), st, dust)
    def x_destroyBlock(s, p): s.emit('set', cells=s.sel1(p), state='minecraft:air', dust=True)
    def x_replaceBlocks(s, sel, st, dust): s.emit('change', cells=sel, state=st, dust=dust or None)
    def x_modifyBlocks(s, sel, f, dust): s.emit('change', cells=sel, **s.state_fn(f), dust=dust or None)
    def x_modifyBlock(s, p, f, dust): s.x_modifyBlocks(s.sel1(p), f, dust)
    def x_cycleBlockProperty(s, p, prop): s.emit('change', cells=s.sel1(p), cycle={s.prop(prop): CYCLES.get(prop.path, ['false', 'true'])})
    def x_toggleRedstonePower(s, sel): s.emit('power', cells=sel)
    def x_restoreBlocks(s, sel): s.emit('restore', cells=sel)
    def x_incrementBlockBreakingProgress(s, p): s.emit('crack', at=p)
    def x_toggleControls(s, p): s.emit('change', cells=s.sel1(p), cycle={'virtual': ['false', 'true']})

    # world: machines
    def x_setKineticSpeed(s, sel, v): s.emit('speed', cells=sel, rpm=float(v))
    def x_multiplyKineticSpeed(s, sel, v): s.emit('speed', cells=sel, times=float(v))
    def x_modifyKineticSpeed(s, sel, f):
        zero, one, two = (s.apply(f, [float(x)]) for x in (0, 1, 2))
        if zero == 0 and two == one * 2: s.emit('speed', cells=sel, times=float(one))
        elif zero == one == two: s.emit('speed', cells=sel, rpm=float(one))
        else: raise Unknown('kinetic speed function')
    def x_rotateBearing(s, p, a, n): s.emit('bearing', at=p, by=a, ticks=n)
    def x_movePulley(s, p, a, n): s.emit('pulley', at=p, by=a, ticks=n)
    def x_animateBogey(s, p, a, n): s.emit('bogey', at=p, by=a, ticks=n + 1)
    def x_moveDeployer(s, p, a, n): s.emit('deployer', at=p, by=a, ticks=n)
    def x_propagatePipeChange(s, p): s.emit('flow', at=p)
    def x_flapFunnel(s, p, out): s.emit('flap', at=p, out=out)
    def x_instructArm(s, p, phase, item, i): s.emit('arm', at=p, phase=phase.path.rpartition('.')[2].lower(), item=item, target=i)
    def x_setFilterData(s, sel, cls, item): s.emit('data', cells=sel, set={'Filter': s.enc(item)})
    def x_setCraftingResult(s, p, item): s.emit('machine', at=p, call='craft_result', item=item)
    def x_connectCrafterInvs(s, a, b): s.emit('connect', a=a, b=b)
    def x_animateTrainStation(s, p, on): s.emit('data', cells=s.sel1(p), set={'ForceFlag': on})
    def x_conductorBlaze(s, p, on): s.emit('data', cells=s.sel1(p), set={'TrainHat': on})
    def x_changeSignalState(s, p, st): s.emit('data', cells=s.sel1(p), set={'State': st.path.rpartition('.')[2]})
    def x_setDisplayBoardText(s, p, line, t): s.emit('board', at=p, line=line, text=s.text_arg(t))
    def x_dyeDisplayBoard(s, p, line, c): s.emit('board', at=p, line=line, dye=c.path.rpartition('.')[2].lower() if c else '')
    def x_flashDisplayLink(s, p): s.emit('machine', at=p, call='flash')

    def x_modifyBlockEntityNBT(s, sel, cls, f, redraw=False):
        log = []
        s.apply(f, [Rec(log, 'nbt')])
        out = {}
        for path, a in log:
            if not path.startswith('nbt.put'): raise Unknown('nbt ' + path)
            v = a[1]
            if isinstance(v, Obj): v = {'lang': v['key']}
            out[a[0]] = v if isinstance(v, (bool, str, dict)) else s.enc(v)
        if out: s.emit('data', cells=sel, set=out)

    def x_modifyBlockEntity(s, p, cls, f):
        log = []
        s.apply(f, [Rec(log, 'be')])
        s.machine(p, log)

    def machine(s, p, log):
        e = lambda call, **kw: s.emit('machine', at=p, call=call, **kw)
        sets = {}
        for path, a in log:
            tail = path.rpartition('.')[2]
            if tail == 'setAnimatedSpeed': s.emit('data', cells=s.sel1(p), set={'AnimatedSpeed': s.enc(float(a[0]))})
            elif path == 'be.getInventory().insertItem' or path == 'be.getInventory().setItem': e('insert', item=a[1])
            elif path == 'be.inputInv.setStackInSlot': e('insert', item=a[1])
            elif path == 'be.checkCompletedRecipe': e('craft')
            elif path == 'be.ejectWholeGrid': e('eject_grid')
            elif path == 'be.getPressingBehaviour().start': e('press', mode=a[0].path.rpartition('.')[2].lower())
            elif path == 'be.startProcessingBasin': e('process')
            elif path == 'be.getPressingBehaviour().makePressingParticleEffect': e('press_dust', to=a[0], item=a[1])
            elif path == 'be.getPressingBehaviour().makeCompactingParticleEffect': e('compact_dust', to=a[0], item=a[1])
            elif tail == 'fill': e('fill', fluid=a[0].id, amount=a[0].n)
            elif tail == 'drain': e('drain', amount=a[0])
            elif tail == 'setContainedFluid': e('fill', fluid=a[0].id, amount=a[0].n)
            elif tail in ('getInventory', 'getPressingBehaviour', 'getTankInventory', 'getLevel', 'getCapability', 'getBlockPos',
                          'getBehaviour', 'allowInsertion', 'getPrimaryHandler'): pass
            elif path in ('be.animationTicks=', 'be.animationInward=', 'be.heldBox=', 'be.previouslyUnwrapped='): sets[path[3:-1]] = a[0]
            elif tail == 'applyMaterialIfValid': s.emit('data', cells=s.sel1(p), set={'Material': a[0].id})
            elif tail == 'onSpeedChanged': s.emit('flow', at=p)
            elif tail == 'setFilter' and len(a) == 2: e('side_filter', side=a[0], item=a[1])
            elif path == 'be.getBehaviour().setValue': s.emit('data', cells=s.sel1(p), set={'ScrollValue': a[0]})
            elif path == 'be.disabled=': s.emit('data', cells=s.sel1(p), set={'Disabled': a[0]})
            elif path == 'be.forceFlag=': s.emit('data', cells=s.sel1(p), set={'ForceFlag': a[0]})
            elif path == 'be.startAnimation': e('frog', item=a[0], out=a[1])
            elif path in ('be.connections.add', 'be.connections.remove'): e('chain', to=a[0], on=tail == 'add')
            elif path == 'be.activateDeferred': e('eject')
            elif path == 'be.applyTextManually': s.emit('board', at=p, line=a[0], text=s.text_arg(a[1]))
            elif path == 'be.manuallyAddedItems.add': e('insert', item=a[0])
            elif path == 'be.requestData=': sets['order'] = a[0]
            elif path == 'be.priceTag.setFilter': sets['price'] = a[0]
            elif path == 'be.priceTag.count=': sets['cost'] = a[0]
            elif path == 'be.facing=': sets['facing'] = a[0]
            elif path == 'be.panels.get': slot = a[0].path.rpartition('.')[2].lower()
            elif path.startswith('be.panels.get()'):
                op = path[len('be.panels.get()'):]
                if op == '.setFilter': e('panel', slot=slot, item=a[0])
                elif op == '.redstonePowered=': e('panel', slot=slot, powered=a[0])
                elif op == '.active=': e('panel', slot=slot, active=a[0])
                elif op == '.count=': e('panel', slot=slot, count=a[0])
                elif op == '.bulb.setValue': e('panel', slot=slot, flash=True)
                elif op == '.disconnectAll': e('panel', slot=slot, disconnect=True)
                elif op == '.addConnection': e('panel', slot=slot, connect=[*a[0][1], a[0][2].path.rpartition('.')[2].lower()])
                elif op == '.targetedBy.get': source = [*a[0][1], a[0][2].path.rpartition('.')[2].lower()]
                elif op == '.targetedBy.get().arrowBendMode=': e('panel', slot=slot, bend=a[0], source=source)
                else: raise Unknown('panel ' + op)
            else: raise Unknown(f'machine {path} {a!r}')
        if 'animationTicks' in sets:
            e('pack', inward=sets['animationInward'], item=sets.get('previouslyUnwrapped') if sets['animationInward'] else sets['heldBox'])
        elif 'heldBox' in sets: e('pack_clear')
        if 'order' in sets:
            e('shop', items=sets['order']['encodedRequest'], price=sets.get('price'), cost=sets.get('cost'), side=sets['facing'])

    # world: items and entities
    def x_createItemOnBeltLike(s, p, side, item): s.emit('put', at=p, side=side, item=item); s.x_flapFunnel(Pos((p[0], p[1] + 1, p[2])), True)
    def x_createItemOnBelt(s, p, side, item):
        l = s.link(); s.emit('put', at=p, side=side, item=item, **{'as': l}); s.x_flapFunnel(Pos((p[0], p[1] + 1, p[2])), True); return l
    def x_removeItemsFromBelt(s, p): s.emit('take', at=p)
    def x_stallBeltItem(s, l, on): s.emit('stall', link=l, on=on)
    def x_changeBeltItemTo(s, l, item): s.emit('swap', link=l, item=item)
    def x_createItemEntity(s, at, motion, item):
        l = s.link(); s.emit('entity', type='minecraft:item', at=at, motion=motion if any(motion) else None, item=item, **{'as': l}); return l
    def x_createEntity(s, f):
        o = s.apply(f, [Rec([], 'world')])
        l = s.link(); s.emit('entity', type=o['type'], at=o['at'], motion=o.get('motion'), yaw=o.get('yaw'), color=o.get('color'), item=o.get('box'), **{'as': l}); return l
    def x_modifyEntity(s, l, f):
        if isinstance(f, Static) and f.path == 'ref:Entity::discard': s.emit('remove', link=l); return
        log = []; s.apply(f, [Rec(log, 'e')])
        for path, a in log:
            if path == 'e.setDeltaMovement': s.emit('push', link=l, motion=Vec(map(float, a[0] if len(a) == 1 else a)))
            elif path == 'e.setSheared': s.emit('shear', link=l, on=a[0])
            else: raise Unknown('entity ' + path)
    def x_modifyEntities(s, cls, f):
        t = {'ItemEntity.class': 'minecraft:item', 'SuperGlueEntity.class': 'create:super_glue', 'Blaze.class': 'minecraft:blaze', 'PackageEntity.class': 'create:package'}[cls.path]
        if isinstance(f, Static) and f.path == 'ref:Entity::discard': s.emit('remove', type=t); return
        try: log = []; s.apply(f, [Rec(log, 'e')])
        except Unknown as x:
            if 'LESS_THAN' in str(x): s.emit('remove', type=t, below=1); return
            raise
        for path, a in log:
            if path == 'e.setItem': s.emit('swap', type=t, item=a[0])
            else: raise Unknown('entities ' + path)


def registrations(src):
    names = {}
    for f in ('AllBlocks', 'AllItems'):
        t = (src / f'{f}.java').read_text()
        for m in re.finditer(r'(?:Entry<[^=;]*?>|DyedBlockList<[^=]*?>)\s+([A-Z0-9_]+(?:\s*,\s*[A-Z0-9_]+)*)\s*=\s*(.*?);', t, re.S):
            ids = re.findall(r'"([a-z0-9_]+)"', m[2])
            for n in re.split(r'\s*,\s*', m[1]): names[n] = ids[0] if ids and ids[0] else n.lower()
        for m in re.finditer(r'([A-Z0-9_]+)\s*=\s*(?:ingredient|taggedIngredient|sequencedIngredient)\("([a-z0-9_]+)"', t): names[m[1]] = m[2]
        if f == 'AllItems': names.update({'CRUSHED_' + k: 'crushed_raw_' + k.lower() for k in ()})
    return names


def storyboards(java):
    """(template, method, [subjects as field names]) in registration order, and the tags of each."""
    text = re.sub(r'//[^\n]*', '', java)
    out = []
    for st in re.split(r';\s*\n', text):
        if 'addStoryBoard' not in st: continue
        subj = re.search(r'forComponents\((.*?)\)\s*\.addStoryBoard', st, re.S)
        boards = re.findall(r'addStoryBoard\((?:(All\w+\.\w+),\s*)?"([\w/]+)",\s*(\w+)::(\w+)', st)
        for item, template, cls, m in boards:
            out.append((template, f'{cls}::{m}', ['AllBlocks.TRACK'] if subj and 'TrackMaterial' in subj[1] else re.findall(r'All\w+\.\w+', subj[1]) if subj else [item]))
    return out


def tag_list(java, names):
    """AllCreatePonderTags: id, icon, whether it is in the index, and every item in order."""
    java = re.sub(r'//[^\n]*', '', java)
    ids = dict(re.findall(r'([A-Z_]+) = loc\("(\w+)"\)', java))
    def item(ref):
        ref = ref.strip()
        if m := re.fullmatch(r'(?:Blocks|Items)\.([A-Z_]+)', ref): return 'minecraft:' + m[1].lower()
        if m := re.fullmatch(r'All(?:Blocks|Items)\.([A-Z_0-9]+)\.get\(DyeColor\.([A-Z_]+)\)', ref):
            return f'create:{m[2].lower()}_' + DYED[m[1]]
        if m := re.fullmatch(r'All(?:Blocks|Items)\.([A-Z_0-9]+)(?:\.get\(\))?', ref): return 'create:' + names[m[1]]
        raise Unknown('tag item ' + ref)
    out = {}
    for m in re.finditer(r'registerTag\(([A-Z_]+)\)(.*?)\.register\(\);', java, re.S):
        out[m[1]] = {'id': 'create:' + ids[m[1]], 'icon': item(re.search(r'\.item\((All\w+\.\w+\.get\(\)|\w+\.\w+)', m[2])[1]),
                     'index': '.addToIndex()' in m[2], 'items': []}
    for m in re.finditer(r'addToTag\(([A-Z_]+)\)(.*?);', java, re.S):
        out[m[1]]['items'] += [item(x) for x in re.findall(r'\.add\((.*?)\)\s*(?=\.add|$)', m[2].strip(), re.S)
                                if x != 'computer']  # ComputerCraft's, added only when that mod is loaded
    return list(out.values())


DYED = {'SEATS': 'seat', 'PACKAGE_POSTBOXES': 'postbox', 'TABLE_CLOTHS': 'table_cloth', 'DYED_VALVE_HANDLES': 'valve_handle'}
DYES = 'white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split()


def main():
    ir = json.load(open(sys.argv[1])); src = Path(sys.argv[2]); jar = zipfile.ZipFile(sys.argv[3])
    lang = json.loads(jar.read('assets/create/lang/en_us.json'))
    names = registrations(src)
    c = Compiler(ir, names, jar, lang)
    boards = storyboards((src / 'AllCreatePonderScenes.java').read_text())
    done, fails = {}, []
    for template, method, subj in boards:
        if (template, method) in done: continue
        try: done[template, method] = c.scene(method, template)
        except (Unknown, KeyError, TypeError, AttributeError, IndexError) as x:
            fails.append((method, template, f'{type(x).__name__}: {x}'))
            if '-v' in sys.argv and not isinstance(x, Unknown): raise
    print(len(boards), 'registrations', len(done), 'compiled', len(fails), 'failed')
    for f in fails: print('  ', *f)
    if '--write' in sys.argv or '--check' in sys.argv:
        if fails: sys.exit(1)
        write(done, boards, names, tag_list((src / 'AllCreatePonderTags.java').read_text(), names), '--check' in sys.argv)
    return done, boards, names, jar


def write(done, boards, names, tags, check):
    files, keys = {}, {}
    for key, scene in done.items():
        name = scene['id']
        while f'scenes/{name}.json' in files: name += '_'
        keys[key] = f'physblock:{name}'
        files[f'scenes/{name}.json'] = scene
    subjects = {}
    for template, method, subj in boards:
        for ref in subj:
            field = ref.split('.')[1]
            for item in [f'{dye}_{DYED[field]}' for dye in DYES] if field in DYED else [names[field]]:
                subjects.setdefault('create:' + item, []).append(keys[template, method])
    files['index.json'] = {'scenes': subjects, 'tags': tags}
    text = {k: json.dumps(v, ensure_ascii=False, separators=(',', ':')) + '\n' for k, v in files.items()}
    old = {str(p.relative_to(OUT)): p.read_text() for p in OUT.rglob('*.json') if 'flying' not in str(p)} if OUT.exists() else {}
    if check:
        bad = sorted(k for k in text.keys() | old.keys() if text.get(k) != old.get(k))
        print('out of date:' if bad else 'up to date', *bad); sys.exit(bool(bad))
    for k in old.keys() - text.keys(): (OUT / k).unlink()
    for k, v in text.items():
        (OUT / k).parent.mkdir(parents=True, exist_ok=True); (OUT / k).write_text(v)
    print(len(subjects), 'subjects', len(tags), 'tags', len(text), 'files')


if __name__ == '__main__':
    main()
