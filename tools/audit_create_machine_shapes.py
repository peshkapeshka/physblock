#!/usr/bin/env python3
"""Read-only audit of the pinned Create machine corpus against production consumer shapes.

Models the default footprint (no external mods, no world's overriding data packs)
and verifies all shapes even when an original gate excludes a recipe. This is
not an in-game registry probe: use a native fixture to verify active publication.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

from gen_create_processing import TYPES, SINGLE, item_ingredient, validate_gates
from gen_create_recipes import (CONDITIONS, CREATE_SHA256, DEFAULT_CREATE, DEFAULT_HORIZON,
                                RENAMED_ITEMS, RECIPE_PREFIX, ROOT, declared_items, identifiers)


def read(path):
    return json.loads(path.read_bytes())


def raw_tags(roots, registry):
    combined = {}
    for root in roots:
        for file in sorted(root.glob(f'data/*/tags/{registry}/**/*.json')):
            _, ns, _, _, path = file.relative_to(root).as_posix().split('/', 4)
            doc = read(file)
            name = f'{ns}:{path[:-5]}'
            values = combined.setdefault(name, [])
            if doc.get('replace', False):
                values.clear()
            for member, _ in identifiers(doc.get('remove', [])):
                values[:] = [m for m in values if m != member]
            for member, _ in identifiers(doc.get('values', [])):
                if member not in values:
                    values.append(member)
    return combined


def in_tag(tag, raw, ids, seen=frozenset()):
    if tag in seen or len(seen) > 32:
        return set()
    matches = set()
    for member in raw.get(tag, []):
        if member.startswith('#'):
            matches |= in_tag(member[1:], raw, ids, seen | {tag})
        elif member in ids:
            matches.add(member)
    return matches


def gate(c, tags, items):
    kind = c['type']
    if kind == 'neoforge:mod_loaded':
        return c['modid'] in {'minecraft', 'physblock'}
    if kind == 'neoforge:tag_empty':
        return not in_tag(c['tag'], tags, items)
    if kind == 'neoforge:not':
        return not gate(c['value'], tags, items)
    raise ValueError(c)


def dry_item(i):
    return ((isinstance(i, str) and i != '')
            or (isinstance(i, list) and i and all(isinstance(t, str) and t for t in i)))


def block_tag(i):
    return (isinstance(i, dict) and set(i) == {'type', 'tag'}
            and i['type'] == 'neoforge:block_tag' and isinstance(i['tag'], str))


def fluid_input(i, components=False):
    if not isinstance(i, dict) or type(i.get('amount')) is not int or i['amount'] <= 0:
        return False
    body = set(i) - {'amount'}
    if body == {'fluid'} or body == {'tag'}:
        return isinstance(i[next(iter(body))], str)
    return (components and body == {'fluid', 'components'} and i['fluid'] == 'create:potion'
            and isinstance(i['components'], dict)
            and set(i['components']) == {'create:potion_fluid_bottle_type', 'minecraft:potion_contents'}
            and i['components']['create:potion_fluid_bottle_type'] == 'regular'
            and isinstance(i['components']['minecraft:potion_contents'], dict)
            and set(i['components']['minecraft:potion_contents']) == {'potion'}
            and isinstance(i['components']['minecraft:potion_contents']['potion'], str))


def item_output(out):
    count = out.get('count', 1)
    chance = out.get('chance', 1)
    return (isinstance(out.get('id'), str)
            and type(count) is int and 1 <= count <= 99
            and type(chance) in (int, float) and 0 <= chance <= 1
            and set(out) <= {'id', 'count', 'chance'})


def fluid_output(out):
    return (set(out) == {'id', 'amount'} and isinstance(out['id'], str)
            and type(out['amount']) is int and out['amount'] > 0)


def shape(recipe):
    family = recipe['type']
    inputs, outputs = recipe['ingredients'], recipe['results']
    base = {'type', 'ingredients', 'results', CONDITIONS}
    if family in {'create:crushing', 'create:cutting', 'create:milling'}:
        base.add('processing_time')
        duration = recipe.get('processing_time')
        if type(duration) is not int or duration <= 0:
            return False
    if family in {'create:mixing', 'create:compacting'}:
        base.add('heat_requirement')
        if recipe.get('heat_requirement', 'none') not in {'none', 'heated', 'superheated'}:
            return False
    if family in {'create:deploying', 'create:item_application'}:
        base.add('keep_held_item')
        if type(recipe.get('keep_held_item', False)) is not bool:
            return False
    if not set(recipe) <= base:
        return False
    if not inputs or not outputs:
        return False
    if family in SINGLE and len(inputs) != 1:
        return False
    if family in {'create:deploying', 'create:item_application', 'create:filling'} and len(inputs) != 2:
        return False
    if family == 'create:filling':
        return dry_item(inputs[0]) and fluid_input(inputs[1], True) and len(outputs) == 1 and item_output(outputs[0])
    if family == 'create:emptying':
        return dry_item(inputs[0]) and len(outputs) == 2 and item_output(outputs[0]) and fluid_output(outputs[1])
    if family in {'create:mixing', 'create:compacting'}:
        return (all(dry_item(i) or fluid_input(i) or block_tag(i) for i in inputs)
                and all(item_output(o) or fluid_output(o) for o in outputs))
    return (all(dry_item(i) for i in inputs) and all(item_output(o) for o in outputs)
            and (family not in {'create:pressing', 'create:sandpaper_polishing'} or len(outputs) == 1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--create', type=Path, default=DEFAULT_CREATE)
    parser.add_argument('--horizon-data', type=Path, default=DEFAULT_HORIZON)
    args = parser.parse_args()
    if hashlib.sha256(args.create.read_bytes()).hexdigest() != CREATE_SHA256:
        parser.error('expected pinned original Create 6.0.10-280 binary jar')
    roots = [args.horizon_data, args.root]
    items = set(read(args.horizon_data / 'items.json')) | set(declared_items([args.root]))
    blocks = set(read(args.horizon_data / 'registries.json')['minecraft:block']['entries']) | {
        f'{p.parts[-4]}:{p.stem}' for p in args.root.glob('data/*/horizon/block/*.json')
    }
    fluids = {'minecraft:water', 'minecraft:flowing_water', 'minecraft:lava', 'minecraft:flowing_lava'}
    for p in args.root.glob('data/*/horizon/fluid/**/*.json'):
        _, ns, _, _, *name = p.relative_to(args.root).parts
        fluids.add(ns + ':' + Path(*name).as_posix()[:-5])
    tags = raw_tags(roots, 'item')
    block_tags = raw_tags(roots, 'block')
    fluid_tags = raw_tags(roots, 'fluid')
    totals = defaultdict(Counter)
    failures = {}

    def usable(i):
        if block_tag(i):
            return bool(in_tag(i['tag'], block_tags, blocks) & items)
        if fluid_input(i, True):
            return i.get('fluid') in fluids or bool(in_tag(i.get('tag'), fluid_tags, fluids))
        return any((t in items if not t.startswith('#') else in_tag(t[1:], tags, items))
                   for t in (i if isinstance(i, list) else [i]))

    with ZipFile(args.create) as jar:
        for p in sorted(jar.namelist()):
            if not p.startswith(RECIPE_PREFIX) or not p.endswith('.json'):
                continue
            original = json.loads(jar.read(p))
            family = original['type']
            if family not in TYPES:
                continue
            t = totals[family]
            t['original'] += 1
            local = read(args.root / p)
            expected = dict(original, ingredients=[item_ingredient(i) for i in original['ingredients']],
                            results=[dict(r, id=RENAMED_ITEMS.get(r['id'], r['id'])) for r in original['results']])
            if expected != local or not shape(local):
                failures[p] = 'changed source or unsupported consumer shape'
                continue
            t['shape_supported'] += 1
            gates = local.get(CONDITIONS, [])
            validate_gates(gates)
            if not all(gate(c, tags, items) for c in gates):
                t['default_gated'] += 1
                continue
            missing = [i for i in local['ingredients'] if not usable(i)]
            for o in local['results']:
                lookup = fluids if 'amount' in o else items
                if o['id'] not in lookup and not (lookup is fluids and o['id'] == 'minecraft:milk'
                                                  and 'create:milk' in fluids):
                    missing.append(o)
            if missing:
                t['default_unresolved'] += 1
                failures[p] = {'unresolved': missing}
            else:
                t['default_inputs_outputs_resolve'] += 1
    if {k: c['original'] for k, c in totals.items()} != TYPES:
        parser.error('original recipe corpus has changed')
    print(json.dumps({'families': totals, 'failures': failures}, indent=2))
    if failures:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
