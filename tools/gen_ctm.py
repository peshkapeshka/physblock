"""Create's connected textures as rules the game itself draws (`optifine/ctm`).

`AllSpriteShifts` and the `ConnectedTextureBehaviour`s say which sheet a side of a block has, how the sheet
lies on it, and what it joins. Here that becomes one `.properties` file for each way a side can look, and the
atlas `physblock:create_ctm` that cuts the tiles out of the original jar. No picture is copied.

    python tools/gen_ctm.py <Create 6.0.10 source>

Not like Create: a Large Cogwheel in front of an encased cogwheel doesn't join its side; a roof beside a higher
block that isn't copper stays apart; side faces of crossing pillars.
"""
import json
import os
import shutil
import sys
from collections import defaultdict
from itertools import product

U, UR, R, DR, D, DL, L, UL = (1 << i for i in range(8))
SIDES, CORNERS = U | R | D | L, UR | DR | DL | UL
# `ctm_template.png`: the neighbours that each of its 47 tiles joins.
FULL = [
    0, R, R | L, L, R | D, D | L, U | R | D, R | D | L,
    SIDES | UR, SIDES | DR, SIDES | DL | UL, SIDES | UR | UL,
    D, R | DR | D, R | DR | D | DL | L, D | DL | L, U | R, U | L, U | R | L, U | D | L,
    SIDES | UL, SIDES | DL, SIDES | DR | DL, SIDES | UR | DR,
    U | D, U | UR | R | DR | D, SIDES | CORNERS, U | D | DL | L | UL,
    U | R | DR | D, R | D | DL | L, U | UR | R | D, R | DR | D | L,
    SIDES | UR | DL | UL, SIDES | UR | DR | UL, SIDES | UR | DL, SIDES | DR | UL,
    U, U | UR | R, U | UR | R | L | UL, U | L | UL, U | UR | R | L, U | D | L | UL, U | R | L | UL, U | D | DL | L,
    SIDES | DR | DL | UL, SIDES | UR | DR | DL, SIDES,
]
VECTORS = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1),
           "west": (-1, 0, 0), "east": (1, 0, 0)}
NAMES = {v: k for k, v in VECTORS.items()}
# `Axes::cube`: where the game takes the right and the top of a side's texture to be.
CUBE = {"down": ("east", "south"), "up": ("east", "north"), "north": ("west", "up"),
        "south": ("east", "up"), "west": ("south", "up"), "east": ("north", "up")}


def neg(v):
    return tuple(-c for c in v)


def plus(*vs):
    return tuple(map(sum, zip(*vs)))


def axis_of(side):
    return "xyz"[[c != 0 for c in VECTORS[side]].index(True)]


def positive(side):
    return sum(VECTORS[side]) > 0


# ------------------------------------------------------------------------------------------------
# `AllCTTypes`
# ------------------------------------------------------------------------------------------------

def horizontal(c):
    return c["right"] + 2 * c["left"]


def kryppers(c):
    return 0 if not c["right"] and not c["left"] else 3 if not c["right"] else 2 if not c["left"] else 1


def vertical(c):
    return c["up"] + 2 * c["down"]


def rectangle(c):
    x = 2 if c["left"] and c["right"] else 3 if c["left"] else 1 if c["right"] else 0
    y = 1 if c["up"] and c["down"] else 2 if c["up"] else 0 if c["down"] else 3
    return x + y * 4


def omni(c):
    x, y = c["up"] + 2 * c["down"], c["left"] + 2 * c["right"]
    tl, tr, bl, br = c["tl"], c["tr"], c["bl"], c["br"]
    borders = 4 - c["up"] - c["down"] - c["left"] - c["right"]
    if borders == 0:
        x += tr + 2 * tl
        y += 2 * br + bl
    if borders == 1:
        if not c["right"] and (tl or bl):
            x, y = -1 + bl + 2 * tl, 4
        if not c["left"] and (tr or br):
            x, y = -1 + br + 2 * tr, 5
        if not c["down"] and (tl or tr):
            x, y = -1 + tl + 2 * tr, 6
        if not c["up"] and (bl or br):
            x, y = -1 + bl + 2 * br, 7
    if borders == 2 and (tl or bl or tr or br):
        x += 3
    return x + 8 * y


def roof(c):
    up, down, left, right = c["up"], c["down"], c["left"], c["right"]
    tl, tr, bl, br = c["tl"], c["tr"], c["bl"], c["br"]
    left_drops, right_drops = not left and right and (up or down), left and not right and (up or down)
    if down and not up and (left or right):
        return (0 if br else 5) if left_drops else (2 if bl else 5) if right_drops else 1
    if up and not down and (left or right):
        return (8 if tr else 5) if left_drops else (10 if tl else 5) if right_drops else 9
    if left_drops:
        return 4
    if right_drops:
        return 6
    if not (up and down and left and right):
        return 5
    if bl and tr:
        if tl != br:
            return 12 if tl else 15
        if not tl:
            return 7
    if br and tl:
        if tr != bl:
            return 13 if tr else 14
        if not tr:
            return 11
    return 5


GRID = {horizontal: 2, kryppers: 2, vertical: 2, rectangle: 4, omni: 8, roof: 4}
ROOF_STAIR = [[1, 6, 9, 4], [14, 12, 13, 15], [2, 10, 8, 0], [5, 5, 5, 5]]


# ------------------------------------------------------------------------------------------------
# How a sheet lies on a side
# ------------------------------------------------------------------------------------------------

def frame(side, up=None, right=None, flip_h=False, flip_v=False):
    """`buildContext`: the ways right and up on the sheet, as directions in the world."""
    v = VECTORS[up or ("north" if axis_of(side) == "y" else "up")]
    h = VECTORS[right or ("south" if axis_of(side) == "x" else "west")]
    if positive(side):
        h = neg(h)
    if side == "down":
        h, v = neg(h), neg(v)
    return (neg(h) if flip_h else h, neg(v) if flip_v else v)


def context(mask, side, axes):
    """What joins on the sheet when the neighbours in `mask`, by the game's directions, do."""
    r0, u0 = (VECTORS[n] for n in CUBE[side])
    offsets = {U: u0, UR: plus(u0, r0), R: r0, DR: plus(neg(u0), r0), D: neg(u0), DL: plus(neg(u0), neg(r0)),
               L: neg(r0), UL: plus(u0, neg(r0))}
    joined = {offsets[bit] for bit in offsets if mask & bit}
    h, v = axes
    at = {"up": v, "down": neg(v), "left": neg(h), "right": h}
    at.update(tl=plus(v, neg(h)), tr=plus(v, h), bl=plus(neg(v), neg(h)), br=plus(neg(v), h))
    return {name: offset in joined for name, offset in at.items()}


def tiles(kind, side, axes, kept=None):
    """The tile of the sheet for each of the 47. `kept`: sides, by the game's directions, that join whatever
    is there (true) or don't."""
    def seen(mask):
        for bit, joined in (kept or {}).items():
            mask = mask | bit if joined else mask & ~bit
        return mask
    return tuple(kind(context(seen(mask), side, axes)) for mask in FULL)


def kept_sides(name, state, side):
    """`ConnectedPillarBlock` keeps whether it is joined on the sides beside its axis."""
    if not name.endswith("_pillar"):
        return None
    r0, u0 = CUBE[side]
    ways = {U: u0, R: r0, D: NAMES[neg(VECTORS[u0])], L: NAMES[neg(VECTORS[r0])]}
    return {bit: state[PILLAR_SIDES[state["axis"]][way]] == "true" for bit, way in ways.items()
            if axis_of(way) != state["axis"]}


# ------------------------------------------------------------------------------------------------
# What joins
# ------------------------------------------------------------------------------------------------

def match(blocks, front=False):
    """`blocks`: names, each with the properties it needs."""
    where = "_in_front" if front else ""
    out = [{"type": "match_state" + where, "block": f"create:{name}" if ":" not in name else name, "properties": props}
           for name, props in blocks]
    return out[0] if len(out) == 1 else {"type": "or", "predicates": out}


def unless_covered(blocks):
    """`isBeingBlocked`"""
    return {"type": "and", "predicates": [match(blocks), {"type": "not", "predicate": match(blocks, True)}]}


AXES = ("x", "y", "z")


def casing_blocks(casing, side):
    """`CasingConnectivity`: the blocks whose `side` is this casing."""
    axis = axis_of(side)
    if casing == "copper":
        return [("copper_casing", {}), ("encased_fluid_pipe", {side: "false"})]
    out = [(casing + "_casing", {})]
    if casing in ("andesite", "brass"):
        out.append((casing + "_encased_shaft", {"axis": [a for a in AXES if a != axis]}))
        shaft = "top_shaft" if positive(side) else "bottom_shaft"
        out += [(f"{casing}_encased_{cog}", {"axis": axis, shaft: "false"}) for cog in ("cogwheel", "large_cogwheel")]
    if casing == "andesite":
        out.append(("gearbox", {"axis": axis}))
    return out


def fits(blocks, name, state):
    for other, props in blocks:
        if other == name:
            return all(state.get(k) in (v if isinstance(v, list) else [v]) for k, v in props.items())
    return False


WEATHER = ("", "exposed_", "weathered_", "oxidized_")
STONES = ("andesite", "asurine", "calcite", "crimsite", "deepslate", "diorite", "dripstone", "granite", "limestone",
          "ochrum", "scorchia", "scoria", "tuff", "veridium")
WOODS = ("oak", "spruce", "birch", "acacia", "jungle", "dark_oak", "mangrove", "crimson", "warped", "cherry", "bamboo")


def roofs(shape):
    return [f"{wax}{w}copper_{kind}{shape}" for wax in ("", "waxed_") for w in WEATHER for kind in
            (("shingles", "tiles") if not shape else ("shingle", "tile"))]


def full_roofs():
    vanilla = [f"minecraft:{wax}{w}{b}" for wax in ("", "waxed_") for w in WEATHER
               for b in (["cut_copper"] + (["copper_block"] if not w else ["copper"]))]
    return ([(n, {}) for n in roofs("") + vanilla] + [(n, {"type": ["top", "double"]}) for n in roofs("_slab")]
            + [(n, {}) for n in roofs("_stairs")])


def texture(name):
    return f"create:block/{name}"


def behaviour(name, state, side, shown, model):
    """The sheet of a side of a block that shows the texture `shown`, or None: the sheet's name, its
    type, how it lies and what it joins."""
    axis, end = state.get("axis"), axis_of(side) == "y"
    same = [(name, {})]
    if name.endswith("_encased_cogwheel") and axis_of(side) != axis and shown == texture(name + "_side"):
        upright = axis == "x" or axis == "z" and axis_of(side) == "x"
        back = axis != "y" and not end and positive(side)
        flip_h = axis == "y" or axis == "z" and side == "down" or back
        flip_v = side != "south" if axis == "x" and axis_of(side) == "z" else back
        joins = match([(name, {"axis": axis})])
        return name + "_side", vertical if upright else horizontal, frame(side, flip_h=flip_h, flip_v=flip_v), joins
    if name.endswith("_scaffolding"):
        metal = name.removesuffix("_scaffolding")
        own = [(name, {"bottom": "true"})]
        if state["bottom"] == "false":
            return None
        if end:
            if shown != texture(metal + "_casing"):
                return None
            return metal + "_casing", omni, frame(side), unless_covered(own)
        for sheet in (f"scaffold/{metal}_scaffold", f"scaffold/{metal}_scaffold_inside"):
            if shown == texture(sheet):
                return sheet, horizontal, frame(side), match(own)
        return None
    if name == "metal_girder":
        if state != {"x": "false", "z": "false"} or end or shown != texture("girder_pole_side"):
            return None
        return "girder_pole_side", vertical, frame(side), match([(name, state)])
    if name.endswith("_pillar"):
        return pillar(name, axis, side, shown.split("block/")[1])
    if name.startswith("layered_"):
        sheet = shown.split("block/")[1]
        return sheet, omni if end else kryppers, frame(side), unless_covered(same)
    for casing in ("andesite", "brass", "copper", "shadow_steel", "refined_radiance"):
        blocks = casing_blocks(casing, side)
        if name in [b for b, _ in blocks]:
            if shown != texture(casing + "_casing") or not fits(blocks, name, state):
                return None
            flip = "cogwheel" in name and axis != "y" and not end and positive(side)
            return casing + "_casing", omni, frame(side, flip_h=flip, flip_v=flip), unless_covered(blocks)
    if name == "railway_casing":
        sheet = "railway_casing" if end else "railway_casing_side"
        return sheet, omni, frame(side), unless_covered(same)
    if name.endswith("linear_chassis"):
        along = axis_of(side) == axis
        up, right = None, None
        if not along:
            up = NAMES[tuple(int(a == axis) for a in AXES)]
            if axis != "y":
                right = "down" if not end else "north" if axis == "x" else "east"
        flip = axis != "y" and (along and positive(side) or not along and side == "down")
        flip_h = flip or not along and axis == "x" and not end
        own = [(name, {"axis": axis})]
        joins = unless_covered(own) if along else match(own)
        return shown.split("block/")[1], omni, frame(side, up, right, flip_h, flip), joins
    pane = name.endswith("_pane")
    base = name.removesuffix("_pane")
    sheets = {"framed_glass": (omni, "framed_glass"), "horizontal_framed_glass": (kryppers, "horizontal_framed_glass"),
              "vertical_framed_glass": (vertical, "vertical_framed_glass"),
              "industrial_iron_window": (rectangle, "industrial_iron_window"),
              "ornate_iron_window": (vertical, "ornate_iron_window")}
    sheets.update({f"{w}_window": (vertical, f"{w}_window") for w in WOODS})
    if base == "weathered_iron_window" and not pane:
        sheets[base] = (rectangle, model.split("/")[-1])
    if base in sheets:
        kind, sheet = sheets[base]
        original = "framed_glass" if "framed" in base else base
        if shown != texture("palettes/" + original):
            return None
        if pane:
            return "palettes/" + sheet, kind, frame(side, flip_h=not positive(side)), match(same)
        if end:
            if base not in ("framed_glass", "horizontal_framed_glass"):
                return None
            kind, sheet = omni, "framed_glass"
        return "palettes/" + sheet, kind, frame(side), unless_covered(same)
    plain = name.removeprefix("waxed_")
    for kind in ("shingle", "tile"):
        for w in WEATHER:
            stem = f"{w}copper_{kind}"
            if plain.removesuffix("_slab").removesuffix("_stairs") not in (stem, stem + "s"):
                continue
            if side != "up" or not shown.endswith("roof_top"):
                return None
            sheet = f"copper/{stem}s_top"
            if name.endswith("_stairs") and state.get("half") == "bottom":
                return sheet, stair_tile(state), None, None
            low = name.endswith("_slab") and state.get("type") == "bottom"
            joins = dict(match(full_roofs() + ([] if low else [("minecraft:air", {}), ("minecraft:cave_air", {})])),
                         height="side:>=own" if low else "same|side_above:>0")
            return sheet, roof, frame(side), joins
    return None


def clockwise(side):
    return NAMES[(-VECTORS[side][2], VECTORS[side][1], VECTORS[side][0])]


# `ConnectedPillarBlock.connection`: the property that says whether a side is joined.
PILLAR_SIDES = {"x": {"up": "east", "north": "north", "south": "south", "down": "west"},
                "y": {s: s for s in ("east", "north", "south", "west")},
                "z": {"up": "west", "west": "south", "east": "north", "down": "east"}}


def pillar(name, axis, side, sheet):
    """`RotatedPillarCTBehaviour`"""
    end, flat = axis_of(side) == axis, axis_of(side) == "y"
    joins = match([(name, {"axis": axis})])
    if end:
        joins = unless_covered([(name, {"axis": axis})])
    up = "north" if flat else "up"
    right = "south" if axis_of(side) == "x" else "west"
    if axis == "x" and flat:
        up, right = clockwise(up), clockwise(right)
    elif axis != "y" and not end and not flat:
        up = "east" if axis == "x" else "north"
        right = "up" if positive(side) else "down"
    back = {"x": not positive(side) and axis_of(side) != "x", "y": False,
            "z": side != "north" and not positive(side)}[axis]
    upside = back and not (axis == "x" and side == "north" or axis == "z" and side == "west")
    return sheet, omni if end else rectangle, frame(side, up, right, back, upside), joins


def stair_tile(state):
    """`getStairMapping`"""
    turn = ["south", "west", "north", "east"].index(state["facing"])
    shape = state["shape"]
    if shape.endswith("left"):
        turn = (turn - 1) % 4
    kind = 0 if shape == "straight" else 1 if shape.startswith("inner") else 2
    return ROOF_STAIR[(2 if kind >= 2 else 0) + kind % 2][(2 if turn >= 2 else 0) + turn % 2]


BLOCKS = (
    [f"{c}_casing" for c in ("andesite", "brass", "copper", "shadow_steel", "refined_radiance", "railway")]
    + [f"{c}_encased_{b}" for c in ("andesite", "brass") for b in ("shaft", "cogwheel", "large_cogwheel")]
    + ["gearbox", "encased_fluid_pipe", "linear_chassis", "secondary_linear_chassis"]
    + [b + p for b in ["framed_glass", "horizontal_framed_glass", "vertical_framed_glass", "industrial_iron_window",
                       "ornate_iron_window"] + [f"{w}_window" for w in WOODS] for p in ("", "_pane")]
    + [f"layered_{stone}" for stone in STONES] + [f"{stone}_pillar" for stone in STONES] + ["metal_girder"]
    + [f"{metal}_scaffolding" for metal in ("andesite", "brass", "copper")]
    + ["weathered_iron_window"] + roofs("") + roofs("_slab") + roofs("_stairs")
)


# ------------------------------------------------------------------------------------------------
# Models
# ------------------------------------------------------------------------------------------------

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets")
RULES = os.path.join(ROOT, "physblock", "optifine", "ctm", "physblock_create")
ATLAS = os.path.join(ROOT, "physblock", "atlases", "create_ctm.json")
CUBE_SIDES = {
    "cube_all": dict.fromkeys(VECTORS, "all"),
    "cube_column": {s: "end" if s in ("up", "down") else "side" for s in VECTORS},
    "cube_column_horizontal": {s: "end" if s in ("up", "down") else "side" for s in VECTORS},
    "cube_bottom_top": {s: {"up": "top", "down": "bottom"}.get(s, "side") for s in VECTORS},
    **{s: {"up": "top"} for s in ("slab", "slab_top", "stairs", "inner_stairs", "outer_stairs")},
}


def turned(side, x, y):
    n = VECTORS[side]
    for _ in range(x // 90 % 4):
        n = (n[0], n[2], -n[1])
    for _ in range(y // 90 % 4):
        n = (-n[2], n[1], n[0])
    return NAMES[n]


class Reader:
    def __init__(self, source):
        self.roots = [os.path.join(ROOT, "create")] + [
            os.path.join(source, "src", part, "resources", "assets", "create") for part in ("generated", "main")]
        self.models = {}

    def load(self, *path):
        for root in self.roots:
            file = os.path.join(root, *path)
            if os.path.isfile(file):
                with open(file, encoding="utf-8") as f:
                    return json.load(f)
        raise FileNotFoundError(os.path.join(*path))

    def model(self, name):
        """The textures of a model and either its elements or the vanilla shape it is of."""
        if name not in self.models:
            data = self.load("models", *(name.split(":")[-1] + ".json").split("/"))
            parent, textures, elements, shape = data.get("parent"), {}, None, None
            if parent and parent.startswith("create:"):
                textures, elements, shape = self.model(parent)
            elif parent:
                shape = parent.split("/")[-1]
            self.models[name] = dict(textures, **data.get("textures", {})), data.get("elements", elements), shape
        return self.models[name]

    def shown(self, entry):
        """Each side of a blockstate's model, as it is in the world, with a texture it shows."""
        textures, elements, shape = self.model(entry["model"])
        sides = [(s, "#" + key) for s, key in CUBE_SIDES[shape].items()] if elements is None else [
            (s, face["texture"]) for element in elements for s, face in element["faces"].items()]
        for side, texture_ in sides:
            while texture_.startswith("#"):
                texture_ = textures[texture_[1:]]
            yield turned(side, entry.get("x", 0), entry.get("y", 0)), texture_

    def states(self, name):
        """The properties of each entry and its models."""
        table = self.load("blockstates", name + ".json")
        for key, value in table.get("variants", {}).items():
            yield dict(p.split("=") for p in key.split(",") if p), value if isinstance(value, list) else [value]
        for part in table.get("multipart", []):
            value = part["apply"]
            yield part.get("when", {}), value if isinstance(value, list) else [value]


def short(sheet):
    return sheet.rsplit("/", 1)[-1]


def sprite(sheet, tile):
    return f"physblock:gui/atlases/create_ctm/physblock/{short(sheet)}/{tile}"


def names(joins):
    """What `match` and `unless_covered` made: `horizon.connectBlocks`, and whether a covered one counts."""
    covered = joins["type"] == "and"
    if covered:
        joins = joins["predicates"][0]
    out = [entry(p["block"], p["properties"]) for p in joins.get("predicates", [joins])]
    return " ".join(sorted(out)), covered, joins.get("height")


def entry(block, properties):
    values = lambda v: ",".join(v) if isinstance(v, list) else v
    return ":".join([block] + [f"{k}={values(v)}" for k, v in sorted(properties.items())])


def merged(states):
    """The same states in fewer words: those that differ in one property only become one."""
    rows = [{k: (v,) for k, v in state} for state in sorted(states)]
    for key in sorted({k for row in rows for k in row}):
        groups = defaultdict(set)
        for row in rows:
            groups[tuple(sorted((k, v) for k, v in row.items() if k != key))].update(row.get(key, ()))
        rows = [dict(rest, **({key: tuple(sorted(values))} if values else {})) for rest, values in groups.items()]
    return [{k: list(v) for k, v in row.items()} for row in rows]


def every_state(name, states):
    """The blockstates of pillars leave out the sides they keep."""
    for state, models in states:
        if name.endswith("_pillar"):
            for kept in product(("true", "false"), repeat=4):
                yield dict(state, **dict(zip(("north", "south", "east", "west"), kept))), models
        else:
            yield state, models


def main(source):
    reader = Reader(source)
    # What a rule is, but for the blocks: which states of each block show it, and on which sides.
    rules = defaultdict(lambda: defaultdict(set))
    all_states = defaultdict(set)
    used, weathered = defaultdict(set), False
    for name in BLOCKS:
        for state, models in every_state(name, reader.states(name)):
            if "OR" in state or "AND" in state:
                state = {}
            frozen = tuple(sorted(state.items()))
            all_states[name].add(frozen)
            for model in models:
                for side, shown in reader.shown(model):
                    found = behaviour(name, state, side, shown, model["model"])
                    if found is None:
                        continue
                    sheet, kind, axes, joins = found
                    if isinstance(kind, int):
                        order, grid, joins = (kind,), GRID[roof], (None, False, None)
                    else:
                        order, grid = tiles(kind, side, axes, kept_sides(name, state, side)), GRID[kind]
                        joins = names(joins)
                    if name == "weathered_iron_window":
                        # One of four, by chance: first the choice, then the sheet of the one chosen.
                        weathered, shown = True, "one_of_four/" + sheet[-1]
                    used[sheet, grid].update(order)
                    rules[sheet, order, shown, joins][name, frozen].add(side)
    shutil.rmtree(RULES, ignore_errors=True)
    os.makedirs(RULES)
    count = defaultdict(int)

    def write(name, lines):
        number = count[name]
        count[name] += 1
        with open(os.path.join(RULES, f"{name}_{number}.properties"), "w", encoding="utf-8", newline="\n") as f:
            f.write("# Made by tools/gen_ctm.py\n" + "\n".join(f"{k}={v}" for k, v in lines if v) + "\n")

    for (sheet, order, shown, (joins, covered, height)), where in rules.items():
        by_sides = defaultdict(lambda: defaultdict(set))
        for (name, state), sides in where.items():
            by_sides[tuple(s for s in VECTORS if s in sides)][name].add(state)
        for sides, blocks in by_sides.items():
            matched = []
            for name, states in sorted(blocks.items()):
                whole = states == all_states[name]
                matched += [f"create:{name}"] if whole else [entry("create:" + name, s) for s in merged(states)]
            tile = sprite("weathered_iron_window", shown[-1]) if shown.startswith("one_of_four") else shown
            write(short(sheet), [
                ("matchBlocks", " ".join(matched)), ("matchTiles", tile),
                ("method", "ctm" if joins else "fixed"), ("faces", "all" if len(sides) == 6 else " ".join(sides)),
                ("connect", joins and "block"), ("innerSeams", covered and "true"), ("horizon.connectBlocks", joins),
                ("horizon.connectHeight", height), ("orient", "none"),
                ("tiles", " ".join(sprite(sheet, t) for t in order))])
    sources = [{"type": "minecraft:unstitch", "resource": f"create:block/{sheet}_connected",
                "divisor_x": grid, "divisor_y": grid,
                "regions": [{"sprite": f"physblock:{short(sheet)}/{t}", "x": t % grid, "y": t // grid,
                             "width": 1, "height": 1} for t in sorted(at)]}
               for (sheet, grid), at in used.items()]
    if weathered:
        sources.append({"type": "minecraft:unstitch", "resource": "create:block/palettes/weathered_iron_window",
                        "divisor_x": 1, "divisor_y": 1,
                        "regions": [{"sprite": f"physblock:weathered_iron_window/{i}", "x": 0, "y": 0,
                                     "width": 1, "height": 1} for i in range(1, 5)]})
        write("weathered_iron_window", [
            ("matchBlocks", "create:weathered_iron_window"),
            ("matchTiles", "create:block/palettes/weathered_iron_window"), ("method", "random"), ("symmetry", "all"),
            ("tiles", " ".join(sprite("weathered_iron_window", i) for i in range(1, 5)))])
    with open(ATLAS, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"sources": sources}, f, separators=(",", ":"))
        f.write("\n")
    print(f"{sum(count.values())} rules, {len(sources)} sheets")


if __name__ == "__main__":
    main(sys.argv[1])
