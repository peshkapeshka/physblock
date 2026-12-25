#!/usr/bin/env python3
"""Convert three original Create 6.0.10-280 sequenced assemblies for Horizon."""
import argparse
import hashlib
import json
from zipfile import ZipFile

from gen_create_recipes import CREATE_SHA256, DEFAULT_CREATE, RECIPE_PREFIX, ROOT, ingredient, json_out

KINDS = {'create:deploying': 2, 'create:pressing': 1, 'create:filling': 2}
RECIPES = {'precision_mechanism', 'sturdy_sheet', 'track'}


def convert(doc):
    assert doc['type'] == 'create:sequenced_assembly'
    original_steps = doc['sequence']
    result = dict(doc, ingredient=ingredient(doc['ingredient']), sequence=[])
    for step in original_steps:
        kind = step['type']
        original = step['ingredients']
        assert len(original) == KINDS[kind]
        inputs = []
        for element in original:
            if isinstance(element, dict) and element.get('type') == 'neoforge:single':
                assert kind == 'create:filling' and set(element) == {'type', 'amount', 'fluid'}
                inputs.append({key: element[key] for key in ('fluid', 'amount')})
            else:
                inputs.append(ingredient(element))
        result['sequence'].append(dict(step, ingredients=inputs))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--create', type=type(DEFAULT_CREATE), default=DEFAULT_CREATE)
    parser.add_argument('--root', type=type(ROOT), default=ROOT)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    if hashlib.sha256(args.create.read_bytes()).hexdigest() != CREATE_SHA256:
        parser.error('expected the pinned Create 6.0.10-280 binary')
    paths = {name: RECIPE_PREFIX + 'sequenced_assembly/' + name + '.json' for name in RECIPES}
    with ZipFile(args.create) as create:
        assert set(paths.values()) == {path for path in create.namelist()
                                      if path.startswith(RECIPE_PREFIX+'sequenced_assembly/')
                                      and path.endswith('.json')}
        for path in sorted(paths.values()):
            payload = json_out(convert(json.loads(create.read(path))))
            out = args.root / path
            if args.check:
                if not out.is_file() or out.read_bytes() != payload:
                    parser.error(f'generated recipe missing or outdated: {path}')
            else:
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(payload)
    print(f'{len(paths)} original sequenced assemblies')


if __name__ == '__main__':
    main()
