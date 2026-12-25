#!/usr/bin/env python3
"""Check Create material production routes in original and emitted recipe data.

Default eligibility is data-only, without third-party mods; not proof that a
machine was operated in-game. An intermediate or creative material is not
counted as a missing final-output recipe. With --details, show source IDs.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

from gen_create_recipes import CONDITIONS, CREATE_SHA256, DEFAULT_CREATE, DEFAULT_HORIZON, RECIPE_PREFIX, ROOT, declared_items
from gen_materials import VISIBLE, HIDDEN, COMPAT_METALS, INCOMPLETE
from audit_create_machine_shapes import gate, raw_tags


def destinations(doc):
    def item(result):
        if isinstance(result, str):
            return result
        if isinstance(result, dict) and 'amount' not in result:
            return result.get('id')
    # Several chance rolls in the same recipe may reference one item. Count
    # unique recipe routes, not result slots, and ignore liquid output IDs.
    final = {item(x) for x in [doc.get('result'), *doc.get('results', [])]}
    intermediate = {item(doc.get('transitional_item'))}
    return final - {None}, intermediate - {None}


def audit(project, base, original):
    declared = set(declared_items([project]))
    ids = {'create:' + x for x in (*VISIBLE, *HIDDEN)}
    if not ids <= declared:
        raise ValueError(f'missing material declarations: {sorted(ids-declared)}')
    world_items = set(json.loads((base / 'items.json').read_bytes())) | declared
    tags = raw_tags([base, project], 'item')
    routes = {i: defaultdict(list) for i in sorted(ids)}
    prefix = project / RECIPE_PREFIX
    packaged = {file.relative_to(prefix).as_posix(): json.loads(file.read_bytes())
                for file in prefix.rglob('*.json')}
    source = {name[len(RECIPE_PREFIX):]: json.loads(original.read(name))
              for name in original.namelist() if name.startswith(RECIPE_PREFIX) and name.endswith('.json')}
    for rid in sorted(source.keys() | packaged.keys()):
        before, now = source.get(rid, {}), packaged.get(rid, {})
        for kind, ours, theirs in zip(('final', 'intermediate'), destinations(now), destinations(before)):
            if (ours & ids) != (theirs & ids):
                raise ValueError(f'{rid}: {kind} material outputs changed: {ours & ids} != {theirs & ids}')
            if not ours & ids:
                continue
            if before.get(CONDITIONS) != now.get(CONDITIONS):
                raise ValueError(f'{rid}: material gate changed')
            eligible = all(gate(c, tags, world_items) for c in before.get(CONDITIONS, []))
            for item in ours & ids:
                routes[item][kind if eligible else f'{kind}_gated'].append(rid)
    by_group = defaultdict(list)
    for item, indexed in routes.items():
        group = next((g for g in ('final', 'intermediate', 'final_gated') if indexed[g]), 'no_recipe')
        by_group[group].append(item)
    if set(by_group['final_gated']) != {f'create:crushed_raw_{m}' for m in COMPAT_METALS}:
        raise ValueError(f'unexpected gated materials: {by_group["final_gated"]}')
    if set(by_group['intermediate']) != {f'create:{m}' for m in INCOMPLETE}:
        raise ValueError(f'unexpected intermediates: {by_group["intermediate"]}')
    if by_group['no_recipe'] != ['create:creative_blaze_cake']:
        raise ValueError(f'unexpected materials without any recipe: {by_group["no_recipe"]}')
    return by_group, routes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--create', type=Path, default=DEFAULT_CREATE)
    parser.add_argument('--horizon-data', type=Path, default=DEFAULT_HORIZON)
    parser.add_argument('--details', action='store_true')
    args = parser.parse_args()
    if hashlib.sha256(args.create.read_bytes()).hexdigest() != CREATE_SHA256:
        parser.error('expected pinned Create 6.0.10-280 binary')
    with ZipFile(args.create) as z:
        grouped, routes = audit(args.root, args.horizon_data, z)
    summary = {'materials': len(routes), 'counts': {k: len(v) for k, v in grouped.items()}}
    if args.details:
        summary.update(groups=grouped, recipes=routes)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
