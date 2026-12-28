#!/usr/bin/env python3
"""Compile the Ponder storyboards of Create Aeronautics, Simulated and Offroad (MIT) into scene files.

usage: gen_aero_ponder.py IR.json CREATE_SOURCE_DIR INDEX_DIR AERONAUTICS_DIR SIMULATED_DIR OFFROAD_DIR [--write]
IR.json comes from PonderSourceIr.java over the scene classes, INDEX_DIR holds their Aero/Sim/Offroad
Blocks, Items and PonderScenes classes, the last three are the unpacked jars (language and templates).
Like gen_ponder_scenes.py: anything unknown stops the scene. The special instructions of those mods
become the steps of `ponder::script` named in x_addInstruction.
"""
import json, math, re, sys
from pathlib import Path
import gen_ponder_scenes as base
from gen_ponder_scenes import DIRS, Compiler, Dir, Env, Lambda, Link, Obj, Pos, Rec, Return, Sel, Stack, State, StateFn, Static, Unknown, Vec

MODS = {'Aero': 'aeronautics', 'Sim': 'simulated', 'Offroad': 'offroad'}
PARENT = {'GyroBearing': 'PropellerBearing', 'Vent': 'Burner', 'PropellerBearing': 'PressureItem', 'Burner': 'PressureItem', 'Miniprop': 'PressureItem'}
DYES = base.DYES


class Folder:
    """An unpacked jar."""
    def __init__(s, root): s.root = Path(root)
    def read(s, name): return (s.root / name).read_bytes()


class This(dict):
    """An object of a class in the scene sources."""
    def __init__(s, cls): s.cls = cls


class Seq(Rec):
    """A builder whose steps go into one sequence of a SceneScheduler."""
    def __init__(s, path, ops): super().__init__([], path); s.ops = ops


class Aero(Compiler):
    def __init__(s, ir, names, jars, langs):
        super().__init__(ir, names, None, None); s.jars, s.langs = jars, langs

    def play(s, ns, method, args, template):
        s.ns, s.jar, s.lang = ns, s.jars[ns], s.langs[ns]
        s.ops = []; s.links = 0; s.text = 0; s.title = None; s.scale = 1.; s.y = 0.; s.shadow = True; s.rand = 12345
        s.nbt = base.nbt(s.jar.read(f'assets/{ns}/ponder/{template}.nbt')); s.size = s.nbt['size']; s.plate = [0, 0, s.size[0]]
        cls, name = method.split('::')
        s.invoke(cls, name, [Rec([], 'scene'), Static('util'), *args])
        return {'id': s.title, 'template': f'{ns}:ponder/{template}.nbt', 'plate': s.plate,
                **({'scale': s.scale} if s.scale != 1 else {}), **({'y': s.y} if s.y else {}),
                **({} if s.shadow else {'shadow': False}), 'steps': s.ops}

    # ------------------------------------------------ names
    def id_of(s, path):
        c, _, f = path.rpartition('.')
        for k, ns in MODS.items():
            if c in (k + 'Blocks', k + 'Items'): return f'{ns}:{s.names[c][f]}'

    def item(s, v):
        if isinstance(v, Static) and (i := s.id_of(v.path)): return i
        return super().item(v)

    # ------------------------------------------------ language
    def invoke(s, cls, name, args, this=None):
        c = cls
        while f'{c}::{name}/{len(args)}' not in s.ir and c in PARENT: c = PARENT[c]
        key = f'{c}::{name}'
        if key.endswith('::withinBlockSpace'): return Obj(kind='emitter', data=args[0], motion=Vec((0., 0., 0.)), spread=args[1])
        if key == 'RedstoneScenes::setNBTValue': s.emit('data', cells=s.sel1(args[1]), set={args[2]: s.enc(args[3])}); return None
        if key.endswith('::modifyKineticSpeed') and len(args) == 3: s.emit('speed', cells=args[1], rpm=float(s.apply(args[2], [0.])), swivel=True); return None
        if name in ('windUpMountedPotatoCannon', 'fireMountedPotatoCannon'):
            s.emit('data', cells=args[1], set={'State': 'CHARGING', 'ItemTimer': 20, 'ChargeTimer': args[2], 'Item': 'minecraft:potato'} if len(args) == 3 else
                   {'State': 'FIRING', 'ItemTimer': 0, 'BarrelTimer': 0, 'Item': ''}); return None
        if name == 'linelessTextbox':
            t = s.x_showText(args[4]); t[1]['bare'] = True
            for k, v in (('text', args[1]), ('colored', args[3]), ('pointAt', Vec((args[2][0] + 87, *args[2][1:]))), ('placeNearTarget', None)): s.on_text(t, k, [] if v is None else [v])
            return None
        m = s.ir.get(f'{c}::{name}/{len(args)}')
        if not m: raise Unknown(f'no method {cls}::{name}/{len(args)}')
        e = Env()
        if this is not None: e.v['this'] = this
        for p, a in zip(m['parameters'], args): e.v[p['name']] = a
        old, s.cls = getattr(s, 'cls', c), c
        try: s.run(m['body'], e)
        except Return as r: return r.v
        finally: s.cls = old

    def step(s, k, n, e):
        if k == 'TRY' or (k == 'EXPRESSION_STATEMENT' and n.get('opaque', '').startswith('try')): e.find('pass').v['pass'] = True; return
        if k == 'VARIABLE' and n['name'] == 'configText': e.v['configText'] = 'property_tooltip_' + TOOLTIP; return
        if k == 'VARIABLE' and n['type'] == 'Outliner': return
        super().step(k, n, e)
        if k == 'VARIABLE' and n['type'] == 'int[]' and n['init'] and n['init']['kind'] == 'NEW_ARRAY' and n['init'].get('init') is None: e.v[n['name']] = [0] * len(e.v[n['name']])

    def math(s, k, a, b):
        bits = {'AND': lambda: a & b, 'OR': lambda: a | b, 'LEFT_SHIFT': lambda: a << b, 'RIGHT_SHIFT': lambda: a >> b}.get(k)
        return bits() if bits else super().math(k, a, b)

    def ev(s, n, e):
        if n['kind'] in ('POSTFIX_DECREMENT', 'POSTFIX_INCREMENT') and n['expr']['kind'] == 'ARRAY_ACCESS':
            l, i = s.ev(n['expr']['expr'], e), s.ev(n['expr']['index'], e)
            l[i] += 1 if 'INC' in n['kind'] else -1; return None
        if n['kind'] == 'BITWISE_COMPLEMENT': return ~s.ev(n['expr'], e)
        if n['kind'] == 'ASSIGNMENT' and n['to']['kind'] == 'MEMBER_SELECT':
            o = s.ev(n['to']['recv'], e)
            if isinstance(o, This): o[n['to']['member']] = s.ev(n['expr'], e); return None
        if n['kind'] == 'INSTANCE_OF':
            _, name = re.fullmatch(r'(\w+) instanceof AirPressureScenes.HoveringPressureItem (\w+)', n['opaque']).groups()
            v = e.find('pressureItem').v['pressureItem']; e.v[name] = v
            return v.cls in ('Burner', 'Vent', 'GyroBearing')
        if (n['kind'] == 'IDENTIFIER' and n['name'] == 'this'):
            return e.find('this').v['this']
        return super().ev(n, e)

    def field(s, r, m):
        if isinstance(r, This): return r[m]
        if isinstance(r, Obj) and 'lo' in r and re.fullmatch('(min|max)[XYZ]', m): return r['lo' if m[:3] == 'min' else 'hi']['XYZ'.index(m[3])]
        if isinstance(r, Static) and r.path == 'Math' and m == 'PI': return math.pi
        return super().field(r, m)

    def new(s, t, a):
        t = t.split('.')[-1] if t.startswith(('AirPressureScenes.', 'ChangePropellerRotateInstruction.', 'AltitudeSensorVisualHeightInstruction.')) else t
        if t in PARENT: return This(t)
        if t == 'Random': return Obj(kind='dice')
        if t == 'Matrix3d': return Obj(kind='matrix', c=[a[:3], a[3:6], a[6:]] if a else [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]])
        if t in ('CompoundTag', 'GlobalPos', 'LodestoneTracker'): return Obj()
        if t == 'KeybindWindowElement': return Obj(kind='keys', at=a[0], side=a[1])
        if t == 'AirParticleData': return {'type': 'create:air', 'drag': a[0], 'speed': a[1]}
        if t == 'Color': return Obj(rgb=a)
        if t == 'DustParticleOptions': return {'type': 'minecraft:dust', 'color': '%02x%02x%02x' % tuple(a[0]), 'size': a[1]}
        if t == 'BoundingBox': return Obj(kind='bounds', **dict(zip(('minX', 'minY', 'minZ', 'maxX', 'maxY', 'maxZ'), a)))
        if t == 'RopeStrandElement': return Obj(kind='rope', a=a[0], b=a[1], length=a[2], sag=a[3], floor=a[4] if len(a) > 4 else None)
        if t == 'SceneScheduler': return Obj(kind='scheduler', seqs=[], syncs={})
        if t == 'ScrollingSceneRecord': return Obj(kind='scroll', v=a)
        if t == 'PonderLineRecord': return Obj(kind='line', a=a[0], b=a[1])
        if t == 'Vector3d': return Vec(map(float, a or (0, 0, 0)))
        if t.endswith('Instruction') and t != 'CreateParrotInstruction' or t in ('SetParticles', 'AddSection', 'SetRotationRate', 'StopParticles', 'StopRotation', 'Linear', 'Radial'):
            o = Obj(kind='do', t=t, a=a)
            if t == 'ShowInputInstruction': a[0]['op'] = s.x_showControls(a[0]['at'], a[0]['side'], a[1])
            if t == 'ScrollingSceneInstruction': s.scroll(*a)
            if t == 'ColoredValueSlotInstruction': s.value_slot(*a)
            return o
        return super().new(t, a)

    def on_static(s, r, m, a):
        if isinstance(r, Static):
            p = r.path; full = p + '.' + m; head = p.split('.')[0]
            if head == 'SmoothMovementUtils': return Obj(kind='ease', name=re.sub('(?<!^)([A-Z])', r'_\1', m).lower(), arg=a[0] if a else None)
            if p in ('CustomAnimateWorldSectionInstruction', 'CustomAnimateParrotInstruction', 'AnimateWorldSectionInstruction', 'AnimateParrotInstruction',
                     'SimAnimateBEInstruction', 'CustomMoveBaseShadowInstruction'): return Obj(kind='do', t=m if p != 'CustomMoveBaseShadowInstruction' else 'shadow_' + m, a=a)
            if p == 'Math':
                f = {'sin': math.sin, 'cos': math.cos, 'exp': math.exp, 'toRadians': math.radians, 'abs': abs, 'max': max, 'min': min,
                     'floor': lambda x: float(math.floor(x)), 'ceil': lambda x: float(math.ceil(x)), 'clamp': lambda x, lo, hi: max(lo, min(hi, x))}.get(m)
                if f: return f(*a)
            if p == 'Mth' and m in ('floor', 'ceil'): return getattr(math, m)(a[0])
            if full == 'String.valueOf': return str(a[0])
            if full == 'Create.RANDOM.nextInt': return a[0] + s.dice() * (a[1] - a[0]) // 2 ** 31
            if full == 'Direction.from2DDataValue': return Dir(('SOUTH', 'WEST', 'NORTH', 'EAST')[a[0] % 4])
            if full == 'Direction.fromYRot': return Dir(('SOUTH', 'WEST', 'NORTH', 'EAST')[int(a[0] / 90 + .5) % 4])
            if full == 'AeroLevititeService.INSTANCE.getFluid': return State('aeronautics:levitite_blend')
            if head == 'ForceGroups' and m == 'get': return Obj(color={'PROPULSION': 0x5a7c9f, 'LIFT': 0x8cb6c6, 'GRAVITY': 0x216e55}[p[12:]])
            if full == 'SimItemService.INSTANCE.getBurnTime': return 1600
            if full == 'ExpandedParrotElement.create': return Obj(kind='conveyor_parrot', at=a[0], pose=a[1], plain=True)
            if full == 'AllEntityTypes.POTATO_PROJECTILE.create': return Obj(type='create:potato_projectile')
            if full == 'SimConfigService.INSTANCE.clientLoaded': return False
            if head == 'PonderPalette' and m == 'getColor': return r
            if head == 'Blocks' and m == 'asItem': return Stack(s.item(r))
            if head == 'DataComponentPatch' or full in ('Optional.of', 'Optional.empty'): return Obj()
            if full == 'AABB.unitCubeFromLowerCorner': return Obj(lo=Vec(a[0]), hi=Vec(c + 1. for c in a[0]))
            if full == 'AABB.ofSize': return Obj(lo=Vec(c - d / 2 for c, d in zip(a[0], a[1:])), hi=Vec(c + d / 2 for c, d in zip(a[0], a[1:])))
            if full == 'Vec3.atBottomCenterOf': return Vec((a[0][0] + .5, float(a[0][1]), a[0][2] + .5))
            if full in ('JOMLConversion.toMojang', 'JOMLConversion.toJOML', 'Objects.requireNonNull'): return a[0]
            if head in ('AeroBlocks', 'SimBlocks', 'OffroadBlocks', 'SimItems', 'AeroItems'):
                if m in ('asStack', 'getDefaultInstance'): return Stack(s.item(r), a[0] if a else 1)
                if m in ('getDefaultState', 'defaultBlockState'): return State(s.item(r))
                if m in ('asItem', 'get') and not a: return r
                if m == 'get':
                    dye = a[0].path.rpartition('.')[2].lower()
                    name = {'SimBlocks.PORTABLE_ENGINES': 'portable_engine', 'SimBlocks.DYED_SYMMETRIC_SAILS': 'symmetric_sail', 'AeroBlocks.DYED_ENVELOPE_BLOCKS': 'envelope',
                            'AeroBlocks.ENVELOPE_ENCASED_SHAFTS': 'envelope_encased_shaft', 'SimBlocks.NAMEPLATES': 'nameplate'}[p]
                    return Static(f'id:{"aeronautics" if head == "AeroBlocks" else "simulated"}:{dye}_{name}')
            if p.startswith('item:') and p.endswith('_dye') and m == 'getDyeColor': return Static('DyeColor.' + p[15:-4].upper())
            if full == 'DyeColor.RED.getTextColor': return 0xff0000
            if p.startswith('id:'):
                if m == 'asStack': return Stack(p[3:])
                if m in ('getDefaultState', 'defaultBlockState'): return State(p[3:])
        return super().on_static(r, m, a)

    def on_value(s, r, m, a):
        if isinstance(r, This): return s.invoke(r.cls, m, a, r)
        if isinstance(r, StateFn) and m == 'is': s.only = s.item(a[0]); return True
        if isinstance(r, list) and m == 'clear': r.clear(); return None
        if isinstance(r, Stack) and m == 'setCount': r.count = a[0]; return None
        if isinstance(r, State) and m in ('defaultFluidState', 'createLegacyBlock'): return r
        if isinstance(r, Dir) and m == 'getName': return r.name.lower()
        if isinstance(r, Pos) and m == 'getBottomCenter': return Vec((r[0] + .5, float(r[1]), r[2] + .5))
        if isinstance(r, Stack) and m in ('getDefaultInstance',): return r
        if isinstance(r, Stack) and m == 'applyComponents': return None
        if isinstance(r, list) and m == 'remove': r.remove(a[0]); return True
        if isinstance(r, Lambda) and m == 'get': return s.apply(r, a)
        if isinstance(r, Obj):
            k = r.get('kind')
            if not r and m in ('set', 'build'): return r
            if 'color' in r and m == 'color': return r['color']
            if 'rgb' in r and m == 'asVectorF': return r['rgb']
            if k == 'bounds' and m in r: return r[m]
            if k == 'bounds' and m == 'getCenter': return Pos(r['min' + c] + (r['max' + c] - r['min' + c] + 1) // 2 for c in 'XYZ')
            if k == 'keys' and m == 'builder': return r['op']
            if r.get('type') and m == 'setItem': r['box'] = a[0]; return None
            if r.get('type') and m == 'setPos' and len(a) == 1: r['at'] = a[0]; return None
            if k == 'dice' and m in ('nextDouble', 'nextFloat'): return s.dice() / 2 ** 31
            if k == 'matrix' and m in ('rotateX', 'rotateY'):
                x, y, z = r['c']; c, n = math.cos(a[0]), math.sin(a[0])
                r['c'] = [x, [p * c + q * n for p, q in zip(y, z)], [q * c - p * n for p, q in zip(y, z)]] if m[-1] == 'X' else \
                    [[p * c - q * n for p, q in zip(x, z)], y, [p * n + q * c for p, q in zip(x, z)]]; return r
            if k == 'matrix' and m == 'rotateZ':
                x, y, z = r['c']; c, n = math.cos(a[0]), math.sin(a[0])
                r['c'] = [[p * c + q * n for p, q in zip(x, y)], [q * c - p * n for p, q in zip(x, y)], z]; return r
            if k == 'matrix' and m == 'transform': return Vec(sum(r['c'][j][i] * a[0][j] for j in range(3)) for i in range(3))
            if k == 'rope' and m == 'modify': return Obj(kind='rope_to', rope=r, ticks=a[0], set={})
            if k == 'rope_to':
                if m == 'start': s.emit('rope_to', link=r['rope']['link'], ticks=r['ticks'], **r['set']); return None
                key = {'setSog': 'sag', 'setInterpolator': 'ease', 'setLength': 'length', 'setStart': 'a', 'setEnd': 'b'}[m]
                r['set'][key] = s.ease(a[0]) if key == 'ease' else a[0]; return r
            if k == 'ease' and m == 'apply': return EASE[r['name']](a[0], r['arg'])
            if k == 'line' and m == 'toString': return f"line {r['a']} {r['b']}"
            if k == 'scheduler':
                if m == 'get':
                    while len(r['seqs']) <= a[0]: r['seqs'].append([])
                    return Seq('scene', r['seqs'][a[0]])
                if m == 'run': return s.schedule(r)
            if 'lo' in r and m == 'subtract': return r
        if isinstance(r, Pos) and m == 'getCenter': return Vec(c + .5 for c in r)
        if isinstance(r, Pos) and m == 'multiply': return Pos(c * a[0] for c in r)
        if isinstance(r, Vec) and m == 'multiply': return Vec(c * d for c, d in zip(r, a[0] if len(a) == 1 else a))
        if isinstance(r, (Vec, Pos)) and m == 'cross':
            (x, y, z), (u, v, w) = r, a[0]; return type(r)((y * w - z * v, z * u - x * w, x * v - y * u))
        if isinstance(r, list) and m == 'addAll': r.extend(a[0]); return True
        return super().on_value(r, m, a)

    # ------------------------------------------------ parallel sequences
    def on_scene(s, r, m, a):
        ops = r.ops if isinstance(r, Seq) else s.seq_of.get(id(r[1])) if isinstance(r, tuple) and len(r) == 2 and r[0] in ('text', 'input') else None
        if ops is None: return super().on_scene(r, m, a)
        if isinstance(r, Seq) and r.path == 'scene' and m == 'sync': ops.append({'sync': repr(a[0])}); return None
        if isinstance(r, Seq) and r.path == 'scene' and m == 'getDuration': return sum(o['ticks'] for o in ops if o.get('do') == 'wait')
        old, s.ops = s.ops, ops
        try: v = super().on_scene(Rec(r.log, r.path) if isinstance(r, Seq) else r, m, a)
        finally: s.ops = old
        if isinstance(v, Rec): return Seq(v.path, ops)
        if isinstance(v, tuple) and len(v) == 2 and v[0] in ('text', 'input'): s.seq_of[id(v[1])] = ops
        return v
    seq_of = {}

    def schedule(s, r):
        """SceneScheduler.run"""
        seqs = [{'q': list(q), 't': 0} for q in r['seqs']]; now = 0
        syncs = {}
        for q in seqs:
            for o in q['q']:
                if 'sync' in o: syncs.setdefault(o['sync'], []).append(id(q))
        while any(q['q'] for q in seqs):
            wait = None; moved = False
            for q in seqs:
                while q['q']:
                    if q['t'] > now: wait = min(wait or 10 ** 9, q['t'] - now); break
                    o = q['q'][0]
                    if 'sync' in o:
                        if id(q) in syncs[o['sync']]: syncs[o['sync']].remove(id(q)); moved = True
                        break
                    q['q'].pop(0); moved = True
                    if o['do'] == 'wait': q['t'] += o['ticks']
                    else: s.ops.append(o)
            for q in seqs:
                if q['q'] and 'sync' in q['q'][0] and not syncs[q['q'][0]['sync']]: q['q'].pop(0); q['t'] = now; moved = True
            if wait: now += wait; s.ops.append({'do': 'wait', 'ticks': wait})
            elif not moved: raise Unknown('sequences wait for each other')

    # ------------------------------------------------ special instructions
    def ease(s, f):
        if isinstance(f, Obj): return None if f['name'] == 'linear' else f['name'] if f['arg'] is None else [f['name'], f['arg']]
        v = [round(float(s.apply(f, [i / 20])), 5) for i in range(21)]
        return None if all(abs(x - i / 20) < 1e-4 for i, x in enumerate(v)) else v

    def scroll(s, rec, close_to_far):
        scene, close, far, side, length, ticks = rec['v']
        by = Vec(c * length + 0. for c in side.v)
        s.emit('move', link=close if close_to_far else far, by=Vec(-2 * c for c in by), ticks=0)
        for l in (close, far): s.emit('move', link=l, by=by, ticks=ticks)

    def value_slot(s, scene, at, side, turn, color, ticks):
        c = Vec(p - d * .0234375 for p, d in zip(at, side.v)); e = Vec(0. if d else .0859375 for d in side.v)
        s.frame(Obj(lo=Vec(p - q for p, q in zip(c, e)), hi=Vec(p + q for p, q in zip(c, e))), turn, False, color, ticks)

    def frame(s, bb, turn, big, color, ticks):
        """OBBOutlineInstruction: the twelve edges of a turned box."""
        (sa, ca), (sb, cb), (sy, cy) = ((math.sin(math.radians(v)), math.cos(math.radians(v))) for v in turn)
        # Matrix3d takes its columns one after the other.
        m = [[cb * cy, sa * sb * cy - ca * sy, ca * sb * cy + sa * sy], [cb * sy, sa * sb * sy + ca * cy, ca * sb * sy - sa * cy], [-sb, sa * cb, ca * cb]]
        mid = [(p + q) / 2 for p, q in zip(bb['lo'], bb['hi'])]
        def at(c):
            d = [(bb['hi'] if k else bb['lo'])[i] - mid[i] for i, k in enumerate(c)]
            return Vec(mid[i] + sum(m[j][i] * d[j] for j in range(3)) for i in range(3))
        for axis in range(3):
            for u in (0, 1):
                for v in (0, 1):
                    c = [u, v]; c.insert(axis, 0); d = [u, v]; d.insert(axis, 1)
                    s.emit('line', color=s.colour(color), a=at(c), b=at(d), ticks=ticks, big=big or None)

    def tint(s, c):
        """A PonderPalette name or a number."""
        return s.colour(c) if isinstance(c, Static) else f'{c & 0xffffff:06x}'

    def x_addInstruction(s, f):
        if isinstance(f, Obj) and f.get('kind') == 'show_parrot' and f['el'].get('plain'):
            f['el']['op'] = s.emit('parrot', at=f['el']['at'], pose=s.pose(f['el']['pose']), ticks=f['ticks']); return
        if not (isinstance(f, Obj) and f.get('kind') == 'do'): return super().x_addInstruction(f)
        t, a = f['t'], f['a']
        def run():
            f['run'] = s.link(); f['late'] = f.pop('wait', [])
            return f['run']
        if t in ('SetParticles', 'StopParticles', 'AddSection', 'SetRotationRate', 'StopRotation') and 'run' not in a[0]:
            a[0].setdefault('wait', []).append(f); return
        if t in ('move', 'rotate'): s.emit('move' if t == 'move' else 'turn', link=a[0], by=a[1], ticks=a[2], ease=s.ease(a[3]) if len(a) > 3 else None)
        elif t == 'CreateRopeStrandInstruction':
            o = a[0]; o['link'] = s.link(); s.emit('rope', **{'as': o['link']}, a=o['a'], b=o['b'], length=float(o['length']), sag=float(o['sag']), floor=o['floor'])
        elif t == 'RemoveRopeStrandInstruction': s.emit('remove', link=a[0]['link'])
        elif t in ('torsionSpring', 'steeringWheel'): s.emit('value', at=a[0], key={'torsionSpring': 'Angle', 'steeringWheel': 'TargetAngle'}[t], by=float(a[1]), ticks=a[2])
        elif t in ('ShowInputInstruction', 'ScrollingSceneInstruction', 'ColoredValueSlotInstruction'): pass
        elif t == 'RotateSceneInstruction': s.emit('camera', turn=a[1], tilt=a[0] or None, set=None if a[2] else True)
        elif t == 'DisplayWorldSectionInstruction': s.show_instruction(*a)
        elif t == 'FadeOutOfSceneInstruction': s.emit('hide', link=a[2], side=a[1], ticks=a[0])
        elif t == 'PullTheAssemblerKronkInstruction': s.emit('machine', at=a[0], call='lever', on=a[1], jerk=a[2] or None)
        elif t == 'ChaseAABBWithLinkInstruction': s.emit('box', color=s.colour(a[1]), slot=s.slot(a[2]), lo=a[3]['lo'], hi=a[3]['hi'], ticks=a[4], link=a[0], lag=float(a[5]))
        elif t == 'RedstoneSignalInstruction': s.emit('signal', cells=a[0], power=a[1])
        elif t == 'AirflowAABBInstruction': s.emit('airflow', color=s.colour(a[0]), lo=a[1]['lo'], hi=a[1]['hi'], ticks=a[2], side=a[3], speed=float(a[4]), spacing=float(a[5]), **({'start': a[6], 'stop': a[7]} if len(a) > 6 else {}))
        elif t == 'CustomToggleBaseShadowInstruction': s.emit('shadow')
        elif t == 'shadow_delta': s.emit('shadow', by=a[0], ticks=a[1], ease=s.ease(a[2]))
        elif t == 'TickingStoppingInstruction':
            if 'run' in a[0]: s.emit('end', run=a[0]['run'])
        elif t == 'PropellerParticleSpawningInstruction': s.emit('air', **{'as': run()}, link=a[0], at=a[1], side=a[2], ticks=a[3], amount=float(a[4]), speed=float(a[5]), radius=float(a[6]), solid=(a[7] if len(a) > 7 else False) or None)
        elif t == 'PropellerRotateInstruction':
            s.emit('propeller', **{'as': run()}, at=a[0], link=a[1], side=a[2], rpm=float(a[3]), sails=float(a[4]))
            for x in f['late']: s.x_addInstruction(x)
        elif t == 'SetParticles':
            i, at = a[0], None
            if isinstance(a[1], Pos): at = a.pop(1)
            s.emit('spin', run=i['run'], air={'at': s.enc(at or Pos(p + q for p, q in zip(i['a'][0], i['a'][2].v))), **({'link': a[1].name} if a[1] else {}), 'amount': s.enc(float(a[2])), 'speed': s.enc(float(a[3])), 'radius': s.enc(float(a[4])), 'solid': a[5]})
        elif t == 'StopParticles': s.emit('spin', run=a[0]['run'], air={})
        elif t == 'AddSection': s.emit('spin', run=a[0]['run'], add=a[1])
        elif t == 'SetRotationRate': s.emit('spin', run=a[0]['run'], rpm=float(a[1]))
        elif t == 'StopRotation': s.emit('spin', run=a[0]['run'], stop=float(a[1]))
        elif t == 'SetPropellerSailsInstruction': s.emit('data', cells=s.sel1(a[0]), set={'Sails': s.enc(float(a[1]))})
        elif t == 'CustomGyroBearingTiltInstruction': s.emit('tilt', link=a[0], at=a[1], ticks=a[2], direct=a[3] or None, back=(a[4] if len(a) > 4 else False) or None)
        elif t == 'ChasingLineInstruction': s.chase(a)
        elif t == 'WindstreamInstruction': s.emit('wind', lo=Vec((a[0]['lo'][0] + 87, *a[0]['lo'][1:])), hi=Vec((a[0]['hi'][0] + 87, *a[0]['hi'][1:])), dir=a[1], width=a[2] / 16, color=s.colour(a[3]), slot=a[4], ticks=a[5], hold=a[6])
        elif t == 'OBBOutlineInstruction': s.frame(a[0], a[1], a[2], a[3], a[5])
        elif t == 'OffsetBreakParticlesInstruction': s.emit('crumble', lo=a[0]['lo'], hi=a[0]['hi'], state=a[1])
        elif t in ('Linear', 'Radial'): s.emit('height', at=a[0], ticks=a[1], a=float(a[2]), b=float(a[3]), ease=s.ease(a[4]), radial=t == 'Radial' or None)
        elif t == 'GimbalSensorVisualRotationInstruction': s.emit('machine', at=a[0], call='gimbal', free=a[1])
        elif t == 'NavTableRotationInstruction': s.emit('value', at=a[0], key='Needle', by=float(a[1]), ticks=a[2])
        elif t == 'ScaleSceneInstruction': s.emit('zoom', to=float(a[0]), ticks=a[1])
        elif t == 'TranslateYSceneInstruction': s.emit('lift', to=float(a[0]), ticks=a[1], ease=s.ease(a[2]) if len(a) > 2 else None)
        elif t == 'CustomParrotFlappingInstruction': s.emit('flutter', link=a[0], **({'speed': float(a[1]), 'ticks': a[2]} if len(a) > 1 else {}))
        elif t == 'CustomParrotSectionLockInstruction': s.emit('perch', link=a[1], on=a[0], at=a[2], ticks=a[3])
        elif t == 'ToggleConnectorLockInstruction': s.emit('machine', at=a[0], call='dock_lock', on=a[1])
        elif t == 'LinkDockingConnectorsInstruction': s.emit('machine', at=a[0], call='dock_tank', to=a[1])
        elif t == 'ChangeBoreheadAndContraptionSpeedInstruction': s.emit('borehead', **{'as': run()}, at=a[0], link=a[1], axis=a[2].path[-1].lower(), rpm=float(a[3]))
        elif t == 'StopBoreheadBearingAndContraptionInstruction': s.emit('borehead_stop', at=a[0], run=a[1]['run'], now=a[2] or None)
        else: raise Unknown(f'instruction {t}/{len(a)} {a!r}')

    def on_input(s, r, m, a):
        if m == 'keybind': r[1]['key'] = a[0]; return r
        return super().on_input(r, m, a)
    def show_instruction(s, ticks, side, sel, into):
        s.emit('show', cells=sel, side=side, ticks=ticks, into=s.apply(into, []) if isinstance(into, Lambda) else into)

    def dice(s):
        s.rand = (s.rand * 1103515245 + 12345) % 2 ** 31; return s.rand
    def x_resolve(s, link): return link
    def x_builder(s): return Rec([], 'scene')

    def x_modifyBlockEntityNBT(s, sel, cls, f, redraw=False):
        log = []; s.apply(f, [Rec(log, 'nbt')]); out = {}; into = None
        for path, a in log:
            if path == 'nbt.getCompound': into = a[0]
            elif path == 'nbt.put' and isinstance(a[1], Rec): pass
            elif path.startswith('nbt.getCompound().put'): out.setdefault(into, {})[a[0]] = s.enc(a[1])
            elif path.startswith('nbt.put'): out[a[0]] = s.enc(a[1])
            else: raise Unknown('nbt ' + path)
        if out: s.emit('data', cells=sel if isinstance(sel, Sel) else s.sel1(sel), set=out)

    def x_modifyBlocks(s, sel, f, dust):
        s.only = None; fields = s.state_fn(f)
        s.emit('change', cells=sel, **fields, only=s.only, dust=dust or None)
    def x_modifyBlockEntity(s, p, cls, f):
        if not isinstance(f, Static): super().x_modifyBlockEntity(p, cls, f)  # SmartBlockEntity::markVirtual
    def on_text(s, r, m, a):
        # Both variants of this scene share their id; the language file (and so the original) has the wrench text for both.
        if m == 'text' and a[0] == 'The Thrust can also be reversed using the value box': a = ['The Thrust can also be reversed using a wrench']
        return super().on_text(r, m, a)

    def machine(s, p, log):
        rest, sets = [], {}
        for path, a in log:
            tail = path[3:]
            if tail in ('openHatchOverride=', 'hatchOpenTime='): sets[{'openHatchOverride=': 'HatchOverride', 'hatchOpenTime=': 'Hatch'}[tail]] = a[0]
            elif tail in ('lastHatchOpenTime=', 'getRopeHolder', 'updateDisplayedStrings', 'setMaxDuration'): pass
            elif tail == 'getRopeHolder().renderAttached=': sets['Attached'] = a[0]
            elif tail == 'updateRedstoneStrength': sets['RedstoneStrength'] = a[0]
            elif tail == 'clientFlickLeverTo': s.emit('machine', at=p, call='lever', on=a[0])
            elif tail == 'jerkLever': s.emit('machine', at=p, call='jerk')
            elif tail in ('setCurrentBurnTime', 'setSuperHeated', 'setHeldItem', 'isPowering=', 'setStalled'):
                sets[{'setCurrentBurnTime': 'BurnTime', 'setSuperHeated': 'SuperHeated', 'setHeldItem': 'Item', 'isPowering=': 'Powering', 'setStalled': 'Stalled'}[tail]] = a[0]
            elif tail in ('laser.setVirtualHitPos', 'sensorInteraction.setVirtualHitPos'): sets['Hit'] = a[0]
            else: rest.append((path, a))
        if sets: s.emit('data', cells=s.sel1(p), set={k: s.enc(v) for k, v in sets.items()})
        super().machine(p, rest)

    def chase(s, a):
        a = list(a)
        if isinstance(a[0], Obj):
            old, new = (a.pop(0), a.pop(0)) if isinstance(a[1], Obj) else (Obj(a=a[0]['a'], b=a[0]['a']), a.pop(0))
            size, color, slot, grow, hold, ease = a
        else:
            old, new = Obj(a=a[0], b=a[0]), Obj(a=a[0], b=a[1])
            size, color, *slot, grow, hold, ease = a[2:]; slot = slot[0] if slot else s.slot(a[0])
        s.emit('stretch', slot=slot, color=s.tint(color), width=size / 16, a=[s.enc(old['a']), s.enc(new['a'])], b=[s.enc(old['b']), s.enc(new['b'])], ticks=grow, hold=hold, ease=s.ease(ease))


TOOLTIP = 'goggles'  # SimItemConfigs.displayProperties
EASE = {'cubic_rise': lambda t, _: t ** 3, 'linear': lambda t, _: t, 'quadratic_rise': lambda t, _: t * t, 'quadratic_jump': lambda t, _: 4 * t * (1 - t),
        'cubic_smoothing': lambda t, _: t * t * (3 - 2 * t), 'quadratic_rise_dual': lambda t, _: t * (2 - t)}


def names(index):
    out = {}
    for f in index.glob('*.java'):
        if f.stem[-6:] != 'Blocks' and f.stem[-5:] != 'Items': continue
        t = f.read_text(encoding='utf-8'); d = out[f.stem] = {}
        for m in re.finditer(r'\b([A-Z][A-Z0-9_]+) = (.*?);', t, re.S):
            i = re.search(r'\.(?:block|item|object|entry)\(\s*"([a-z0-9_]+)"|"([a-z0-9_]+)"', m[2])
            d[m[1]] = (i[1] or i[2]) if i else m[1].lower()
    return out


def boards(index):
    """(mod, template, method, extra arguments, [subjects])"""
    out = []
    for k, ns in MODS.items():
        t = (index / f'{k}PonderScenes.java').read_text(encoding='utf-8')
        for st in t.split(';'):
            m = re.search(r'forComponents\((.*?)\)\s*\.addStoryBoard(.*)', st, re.S)
            if not m: continue
            subj = re.findall(r'\w+(?:Blocks|Items)\.\w+|Provider\("(\w+)"\)', m[1]) and [x[0] or ns_item(ns, x[1]) for x in re.findall(r'(\w+(?:Blocks|Items)\.\w+)|Provider\("(\w+)"\)', m[1])]
            for b in re.finditer(r'\.?(?:addStoryBoard)?\(\s*"([\w/]+)",\s*(?:(\w+)::(\w+)|\(\w+, \w+\) -> (\w+)\.(\w+)\(\w+, \w+(?:, (.*?))?\)\s*\))', m[2]):
                extra = b[6]
                if b[2]: method, extra = f'{b[2]}::{b[3]}', None
                else: method = f'{b[4]}::{b[5]}'
                a = [] if not extra else [True] if extra.startswith('true') else [False] if extra.startswith('false') else [This(re.search(r'\.(\w+)\(', extra)[1])]
                out.append((ns, b[1], method, a, subj))
    return out


def ns_item(ns, name): return ('minecraft:' if name == 'slime_ball' else ns + ':') + name


def main():
    ir = json.load(open(sys.argv[1], encoding='utf-8')); index = Path(sys.argv[3])
    jars = {ns: Folder(p) for ns, p in zip(MODS.values(), sys.argv[4:7])}
    langs = {ns: json.loads(j.read(f'assets/{ns}/lang/en_us.json')) for ns, j in jars.items()}
    c = Aero(ir, {**base.registrations(Path(sys.argv[2])), **names(index)}, jars, langs)
    done, fails = {}, []
    todo = boards(index)
    for ns, template, method, a, subj in todo:
        key = (template, method, repr([getattr(x, 'cls', x) for x in a]))
        if key in done: continue
        try: done[key] = c.play(ns, method, a, template)
        except (Unknown, KeyError, TypeError, AttributeError, IndexError, ValueError) as x:
            fails.append((method, template, f'{type(x).__name__}: {x}'))
            if '-v' in sys.argv and not isinstance(x, Unknown): raise
    print(len(todo), 'registrations', len(done), 'compiled', len(fails), 'failed')
    for f in fails: print('  ', *f)
    import collections
    count, keys, data = collections.Counter(), collections.defaultdict(set), collections.defaultdict(set)
    for d in done.values():
        for o in d['steps']:
            count[o['do']] += 1; keys[o['do']] |= set(o)
            if o['do'] == 'data':
                for k, v in o['set'].items(): data[k].add(json.dumps(v)[:40])
            if o['do'] == 'machine': data['machine ' + o['call']].add(json.dumps({k: v for k, v in o.items() if k not in ('do', 'at', 'call')})[:60])
            if o['do'] == 'particles': data['particle ' + o['kind']['type']].add('')
    if '-s' in sys.argv:
        for k, n in count.most_common(): print(n, k, *sorted(keys[k] - {'do'}))
        for k, v in data.items(): print(k, len(v), *list(v)[:4])
    if '--write' in sys.argv and not fails: write(c, done, todo, index)
    return c, done, todo


def tag_list(c, index):
    """The categories of the three mods and what they add to Create's."""
    create = re.sub(r'\s+', ' ', (Path(sys.argv[2]) / 'infrastructure/ponder/AllCreatePonderTags.java').read_text(encoding='utf-8'))
    ids = {k: 'create:' + v for k, v in re.findall(r'(\w+) = loc\("(\w+)"\)', create)}
    tags, order = {}, []
    texts = [(ns, (index / f'{k}PonderTags.java').read_text(encoding='utf-8')) for k, ns in sorted(MODS.items(), key=lambda m: m[0] != 'Sim')]
    for ns, t in texts: ids.update({k: f'{ns}:{v}' for k, v in re.findall(r'(\w+) = \w+\.path\("(\w+)"\)', t)})
    def item(e):
        if 'AeroLevititeService' in e: return 'aeronautics:levitite_blend_bucket'
        if m := re.search(r'NAMEPLATES\.get\(DyeColor\.(\w+)\)', e): return f'simulated:{m[1].lower()}_nameplate'
        k, f = re.match(r'(\w+)\.(\w+)', e).groups()
        if k in ('Items', 'Blocks'): return 'minecraft:' + f.lower()
        if k in ('AllBlocks', 'AllItems'): return 'create:' + c.names[f]
        return c.id_of(f'{k}.{f}')
    for ns, t in texts:
        for st in t.split(';'):
            st = re.sub(r'\s+', ' ', st)
            if m := re.search(r'registerTag\((\w+)\)(.*)', st):
                tags[ids[m[1]]] = {'id': ids[m[1]], 'icon': item(re.search(r'\.item\((.*?)\) \.title', m[2])[1]), 'index': 'addToIndex' in m[2], 'items': []}
            elif m := re.search(r'addToTag\((?:\w+\.)?(\w+)\)(.*)', st):
                t_ = tags.setdefault(ids[m[1]], {'id': ids[m[1]], 'items': []})
                for e in re.split(r'\.add\(', m[2])[1:]:
                    i = item(e)
                    if i not in t_['items']: t_['items'].append(i)
    return list(tags.values())


def write(c, done, todo, index):
    out = base.OUT / 'scenes/flying'; out.mkdir(parents=True, exist_ok=True)
    files, keys, subjects = {}, {}, {}
    for key, scene in done.items():
        name = scene['id']
        while name in files: name += '_'
        files[name] = scene; keys[key] = 'flying/' + name
    for ns, template, method, a, subj in todo:
        k = keys[template, method, repr([getattr(x, 'cls', x) for x in a])]
        for ref in subj:
            i = ref if ':' in ref else c.id_of(ref) or 'create:' + c.names[ref.split('.')[1]]
            dyed = {'aeronautics:dyed_envelope_blocks': 'aeronautics:%s_envelope', 'simulated:portable_engines': 'simulated:%s_portable_engine'}.get(i)
            for i in [dyed % d for d in DYES] if dyed else [i]:
                if k not in subjects.setdefault(i, []): subjects[i].append(k)
    for p in out.glob('*.json'):
        if p.stem not in files: p.unlink()
    dump = lambda v: json.dumps(v, ensure_ascii=False, separators=(',', ':')) + '\n'
    for n, v in files.items(): (out / f'{n}.json').write_text(dump(v), encoding='utf-8', newline='\n')
    (base.OUT / 'flying.json').write_text(dump({'scenes': subjects, 'tags': tag_list(c, index)}), encoding='utf-8', newline='\n')
    print(len(files), 'files', len(subjects), 'subjects')


if __name__ == '__main__':
    main()
