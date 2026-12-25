#!/usr/bin/env python3
"""Check pinned Create recipe coverage, exact optional gates and the agreed exclusions.

Use after the family generators' --check. This audits package data, not in-world
matching, remote mod compatibility, or a running server's data pack overrides.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

from gen_create_recipes import (
    CONDITIONS, CREATE_SHA256, DEFAULT_CREATE, RECIPE_PREFIX, ROOT, STANDARD, declared_items,
)

OUT_OF_SCOPE = {'mechanical_crafting/wand_of_symmetry.json'}
SCAFFOLDS = {
    'andesite_scaffolding_from_andesite_alloy_stonecutting.json': 'create:andesite_scaffolding',
    'brass_scaffolding_from_ingots_brass_stonecutting.json': 'create:brass_scaffolding',
    'copper_scaffolding_from_ingots_copper_stonecutting.json': 'create:copper_scaffolding',
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--create', type=Path, default=DEFAULT_CREATE)
    args = parser.parse_args()
    if hashlib.sha256(args.create.read_bytes()).hexdigest() != CREATE_SHA256:
        parser.error('expected the pinned Create 6.0.10-280 binary')

    with ZipFile(args.create) as create:
        source = {path.removeprefix(RECIPE_PREFIX): json.loads(create.read(path))
                  for path in create.namelist()
                  if path.startswith(RECIPE_PREFIX) and path.endswith('.json')}
    recipe_dir = args.root / RECIPE_PREFIX
    native = {path.relative_to(recipe_dir).as_posix(): json.loads(path.read_bytes())
              for path in recipe_dir.rglob('*.json')}
    declarations = set(declared_items([args.root]))
    missing_scaffolds = {path for path, item in SCAFFOLDS.items() if item not in declarations}
    allowed_missing = OUT_OF_SCOPE | missing_scaffolds
    intersection = source.keys() & native.keys()
    wrong = {
        'missing': sorted((source.keys() - native.keys()) - allowed_missing),
        'invented': sorted(native.keys() - source.keys()),
        'should_be_excluded': sorted(native.keys() & allowed_missing),
        'changed_type': sorted(p for p in intersection if source[p]['type'] != native[p]['type']),
        'changed_gates': sorted(p for p in intersection
                                if source[p].get(CONDITIONS) != native[p].get(CONDITIONS)),
    }
    if any(wrong.values()):
        parser.error(json.dumps({label: paths for label, paths in wrong.items() if paths}, indent=2))
    counts = Counter(recipe['type'] for recipe in native.values())
    standard_total = sum(counts[t] for t in STANDARD)
    print(json.dumps({
        'original': len(source),
        'native': len(native),
        'standard': standard_total,
        'nonstandard': len(native) - standard_total,
        'unchanged_conditional': sum(CONDITIONS in r for r in native.values()),
        'withheld_missing_native_scaffold': sorted(missing_scaffolds),
        'excluded_by_request': sorted(OUT_OF_SCOPE),
        'native_by_type': dict(sorted(counts.items())),
    }, indent=2))


if __name__ == '__main__':
    main()
