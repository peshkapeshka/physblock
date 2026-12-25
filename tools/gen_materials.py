#!/usr/bin/env python3
"""Generate Horizon material items using the Create 6.0.10 jar's models and tags.

Registration, food values and fuel times come from AllItems and BuildersTeaItem
(Create, MIT). Creative visibility and order follow AllCreativeModeTabs.
"""

import argparse
import json
from pathlib import Path
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_JAR = (
    Path.home() / '.gradle/caches/modules-2/files-2.1/com.simibubi.create'
    / 'create-1.21.1/6.0.10-280/62c085fd48fc84b62f88d7bc98b7c4206492c080'
    / 'create-1.21.1-6.0.10-280.jar'
)

# This allowlist comes from AllItems. An item model can also belong to a block,
# a tool, a special item or a model variant with no item of its own.
VISIBLE = (
    'wheat_flour', 'dough', 'cinder_flour', 'rose_quartz', 'polished_rose_quartz',
    'powdered_obsidian', 'sturdy_sheet', 'propeller', 'whisk', 'brass_hand',
    'electron_tube', 'transmitter', 'pulp', 'cardboard', 'precision_mechanism',
    'blaze_cake', 'creative_blaze_cake', 'bar_of_chocolate', 'sweet_roll',
    'chocolate_glazed_berries', 'honeyed_apple', 'builders_tea', 'raw_zinc',
    'andesite_alloy', 'zinc_ingot', 'brass_ingot', 'copper_nugget', 'zinc_nugget',
    'brass_nugget', 'experience_nugget', 'copper_sheet', 'brass_sheet', 'iron_sheet',
    'golden_sheet', 'crushed_raw_iron', 'crushed_raw_gold', 'crushed_raw_copper',
    'crushed_raw_zinc',
)
INCOMPLETE = ('incomplete_precision_mechanism', 'unprocessed_obsidian_sheet', 'incomplete_track')
COMPAT_METALS = ('osmium', 'platinum', 'silver', 'tin', 'lead', 'quicksilver', 'aluminum', 'uranium', 'nickel')
HIDDEN = ('blaze_cake_base', *INCOMPLETE, *(f'crushed_raw_{metal}' for metal in COMPAT_METALS))

# FoodProperties stores nutrition * saturation modifier * 2 as a Java float.
FOOD = {
    'bar_of_chocolate': (6, 3.6000001),
    'sweet_roll': (6, 9.6),
    'chocolate_glazed_berries': (7, 11.2),
    'honeyed_apple': (8, 12.8),
    'builders_tea': (1, 1.2),
}
FUEL = {'cardboard': 1000, 'blaze_cake': 6400, 'creative_blaze_cake': 2147483647}


def declaration(item):
    result = {'template': 'minecraft:paper'}
    components = {}
    if item in INCOMPLETE:
        result['max_stack_size'] = 1
    if item in FOOD:
        nutrition, saturation = FOOD[item]
        components['minecraft:food'] = {'nutrition': nutrition, 'saturation': saturation}
        components['minecraft:consumable'] = {}
    if item == 'builders_tea':
        result['max_stack_size'] = 16
        components['minecraft:food']['can_always_eat'] = True
        components['minecraft:use_remainder'] = {'id': 'minecraft:glass_bottle'}
        components['minecraft:consumable'] = {
            'consume_seconds': 2.1,
            'animation': 'drink',
            'sound': 'minecraft:entity.generic.drink',
            'has_consume_particles': False,
            'on_consume_effects': [{
                'type': 'minecraft:apply_effects',
                'effects': [{
                    'id': 'minecraft:haste',
                    'duration': 3600,
                    'ambient': False,
                    'show_particles': False,
                    'show_icon': False,
                }],
            }],
        }
    if item in FUEL:
        components['minecraft:cooking_fuel'] = {'burn_time': FUEL[item], 'speed_multiplier': 1.0}
    if item == 'experience_nugget':
        result['rarity'] = 'uncommon'
        components['minecraft:enchantment_glint_override'] = True
    if item == 'creative_blaze_cake':
        result['rarity'] = 'epic'
    if components:
        result['components'] = components
    return result


def material_tag(prior, owned, members):
    # Other generators also own entries in common tags, notably NeoForge's
    # optional #c:foods/doughs alias. Regenerating material registrations must
    # not erase their contribution, nor their replace/remove metadata. Keep
    # owned members authoritative rather than carrying stale material members.
    values = list(members)
    for value in prior.get('values', []):
        key = value if isinstance(value, str) else value.get('id')
        if key not in owned and value not in values:
            values.append(value)
    return dict(prior, values=values)


def outputs(jar):
    material_ids = {f'create:{item}' for item in VISIBLE + HIDDEN}
    models = {name.removeprefix('assets/create/models/item/').removesuffix('.json')
              for name in jar.namelist()
              if name.startswith('assets/create/models/item/') and name.endswith('.json')}
    missing = set(VISIBLE + HIDDEN) - models
    if missing:
        raise ValueError(f'Missing item models in Create jar: {", ".join(sorted(missing))}')
    for item in VISIBLE + HIDDEN:
        yield f'data/create/horizon/item/{item}.json', declaration(item)
        yield f'assets/create/items/{item}.json', {
            'model': {'type': 'minecraft:model', 'model': f'create:item/{item}'},
        }
    for name in sorted(jar.namelist()):
        if not (name.startswith('data/') and '/tags/item/' in name and name.endswith('.json')):
            continue
        values = json.loads(jar.read(name))['values']
        members = [entry for entry in values if isinstance(entry, str) and entry in material_ids]
        if members:
            # Preserve vanilla and optional mod entries for the tag that describes the
            # transport pose. The other tags receive only the items owned by this generator.
            path = ROOT / name
            existing = json.loads(path.read_bytes()) if path.is_file() else {}
            keep = values if name == 'data/create/tags/item/upright_on_belt.json' else members
            yield name, material_tag(existing, material_ids, keep)

    tab_path = 'data/physblock/horizon/creative_tab/kinetics.json'
    tab = json.loads((ROOT / tab_path).read_text())
    visible_ids = [f'create:{item}' for item in VISIBLE]
    # The crafter owns this item's declaration. When present, AllItems places
    # it in the material group between the brass hand and electron tube.
    cover = 'create:crafter_slot_cover'
    if cover in tab['items']:
        visible_ids.insert(visible_ids.index('create:electron_tube'), cover)
    remaining = [item for item in tab['items'] if item not in visible_ids]
    tab['items'] = visible_ids + remaining
    yield tab_path, tab


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('jar', nargs='?', type=Path, default=DEFAULT_JAR)
    parser.add_argument('--check', action='store_true', help='report out-of-date generated files')
    args = parser.parse_args()
    outdated = []
    with ZipFile(args.jar) as jar:
        for name, data in outputs(jar):
            path = ROOT / name
            contents = json.dumps(data, indent=2, ensure_ascii=False) + '\n'
            if path.is_file() and path.read_text() == contents:
                continue
            if args.check:
                outdated.append(name)
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(contents)
    if outdated:
        parser.exit(1, 'Out of date:\n' + '\n'.join(outdated) + '\n')


if __name__ == '__main__':
    main()
