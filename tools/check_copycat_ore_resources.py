#!/usr/bin/env python3
"""Verify opaque ore skins using the original 1.21.1 client jar and a Horizon resource export.

Read only; Pillow is used to inspect alpha (including PNG transparency tables).
"""
import argparse
from io import BytesIO
import json
from pathlib import Path
from zipfile import ZipFile

from PIL import Image
from gen_copycats import LIT_ORE_SKINS, ORE_SKINS, ROOT

PROFILE = 'data/create/tags/block/pb_copycat_supported.json'
FULL = [[0, 0, 0, 1, 1, 1]]


def read(path):
    return json.loads(path.read_bytes())


def check(cache, client):
    # Pinned native state IDs are obtained from the same complete cache as its shapes.
    render = read(cache / 'render-definitions.json')
    model_states = read(cache / 'model-states.json')
    facts = read(cache / 'gameplay-facts.json')['states']
    profile = read(ROOT / PROFILE)['values']
    names = set('minecraft:' + n for n in ORE_SKINS + LIT_ORE_SKINS)
    assert len(names) == 18 and names.issubset(profile)
    assert len(profile) == len(set(profile))
    assert not {'minecraft:waxed_copper_ore', 'minecraft:waxed_deepslate_copper_ore'} & set(profile)

    with ZipFile(client) as source:
        for n in sorted(names):
            path = n.split(':')[1]
            state = render[n]
            has_lit = path in LIT_ORE_SKINS
            assert len(state['states']) == (2 if has_lit else 1), n
            if has_lit:
                assert sorted(s['lit'] for s in model_states[n]['states']) == ['false', 'true'], n
            else:
                assert model_states[n]['states'] == [{}], n
            for i in state['states']:
                is_lit = has_lit and state['default'] != i
                f = facts[i]
                assert f['id'] == i and f['item'] == n, n
                assert f['full_collision'] and f['outline'] == FULL and f['solid_render'], n
                assert not f['block_entity'] and not f['offset'], n
                assert f['random_ticks'] is is_lit, n
                assert f['render_shape'] == 'MODEL' and f['friction'] == .6, n
                assert f['emission'] == (9 if is_lit else 0), n
            for load in (source.read, lambda p: (cache / p).read_bytes()):
                # Both the source and current engine must use the ordinary opaque six-face cube.
                statefile = json.loads(load(f'assets/minecraft/blockstates/{path}.json'))
                model_id = f'minecraft:block/{path}'
                assert statefile == {'variants': {'': {'model': model_id}}}, n
                model = json.loads(load(f'assets/minecraft/models/block/{path}.json'))
                assert model == {'parent': 'minecraft:block/cube_all', 'textures': {'all': model_id}}, n
                with Image.open(BytesIO(load(f'assets/minecraft/textures/block/{path}.png'))) as sprite:
                    assert sprite.convert('RGBA').getextrema()[3] == (255, 255), n
    print(f'{len(names)} original opaque ore skins (including both lit states) match native shapes and models; no assets copied.')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--client-jar', type=Path, required=True)
    p.add_argument('--cache', type=Path, required=True)
    args = p.parse_args()
    check(args.cache, args.client_jar)
