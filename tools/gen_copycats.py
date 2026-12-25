#!/usr/bin/env python3
"""Horizon data for CopycatBlock / CopycatPanelBlock / CopycatStepBlock (Create MIT)."""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FACING = ('down', 'up', 'north', 'south', 'west', 'east')
DIR = dict(zip(FACING, [(0,-1,0),(0,1,0),(0,0,-1),(0,0,1),(-1,0,0),(1,0,0)]))
WOOD = "oak spruce birch jungle acacia dark_oak mangrove cherry pale_oak".split()
COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()

# Simple opaque, stateless DropExperienceBlock materials. Add these *after* the
# waxed-copper family: matching on "copper" would invent waxed_copper_ore.
ORE_SKINS = tuple(f'{layer}{ore}_ore'
                  for ore in ('coal','iron','copper','gold','diamond','emerald','lapis')
                  for layer in ('','deepslate_')) + ('nether_gold_ore','nether_quartz_ore')
# Their captured state has the same cube geometry and an explicit lit bit, toggled
# by CopycatBlockEntity.cycleMaterial rather than by the ore's world random ticks.
LIT_ORE_SKINS = ('redstone_ore', 'deepslate_redstone_ore')

def outputs():
    def declare(name, data):
        return f'data/create/horizon/block/{name}.json', data

    yield declare('copycat_base', dict(template='minecraft:gold_block', item=False,
                                        properties={'map_color':61}))
    for panel in (False, True):
        kind = 'panel' if panel else 'step'
        name = 'copycat_' + kind
        dirs = FACING if panel else FACING[2:]
        boxes = {}
        for d in dirs:
            a = next(i for i, n in enumerate(DIR[d]) if n)
            sign = DIR[d][a]
            for half in (None,) if panel else ('bottom', 'top'):
                lo, hi = [0, 0, 0], [1, 1, 1]
                if panel:
                    # AllShapes.CASING_3PX spans the end opposite to the direction property.
                    (hi if sign > 0 else lo)[a] = 3/16 if sign > 0 else 13/16
                else:
                    (lo if sign > 0 else hi)[a] = 0.5
                    (lo if half == 'top' else hi)[1] = 0.5
                boxes[d if panel else f'{d},{half}'] = [lo + hi]
        props = {'facing': {'type': 'enum', 'values': list(dirs)}}
        defaults = {'facing': 'up' if panel else 'south', 'waterlogged':'false'}
        if not panel:
            props['half'] = {'type':'enum','values':['bottom','top']}
            defaults['half'] = 'bottom'
        yield declare(name, {
            'template':'minecraft:heavy_core',
            'properties':{'hardness':3, 'explosion_resistance':6, 'sounds':'minecraft:gold_block',
                          'occludes':False,'requires_tool':True,'map_color':0,'dynamic_light':True},
            'state_properties':props,'default_state':defaults,
            'shapes':{'properties':list(props), 'values':boxes},
        })
        yield f'data/create/loot_table/blocks/{name}.json', {
            'type':'minecraft:block','pools':[{'rolls':1,'condition':{'type':'minecraft:survives_explosion'},
                         'entries':[{'type':'minecraft:item','name':'create:'+name}]}],
            'random_sequence':'create:blocks/'+name,
        }
        yield f'assets/create/items/{name}.json', {'model': {'type':'minecraft:model', 'model':'create:item/'+name}}
    # This tag explicitly names source blocks supported by the native crop renderer. Do not
    # silently accept unsupported full-bounds models, positional special cases or blend layers.
    vanilla = """stone smooth_stone granite polished_granite diorite polished_diorite andesite
        polished_andesite cobblestone mossy_cobblestone stone_bricks mossy_stone_bricks
        cracked_stone_bricks chiseled_stone_bricks bricks mud_bricks packed_mud dirt coarse_dirt
        rooted_dirt grass_block podzol mycelium tuff polished_tuff tuff_bricks chiseled_tuff
        chiseled_tuff_bricks deepslate cobbled_deepslate polished_deepslate deepslate_bricks
        cracked_deepslate_bricks deepslate_tiles cracked_deepslate_tiles chiseled_deepslate
        calcite dripstone_block blackstone polished_blackstone polished_blackstone_bricks
        cracked_polished_blackstone_bricks chiseled_polished_blackstone sandstone
        chiseled_sandstone cut_sandstone smooth_sandstone red_sandstone chiseled_red_sandstone
        cut_red_sandstone smooth_red_sandstone end_stone end_stone_bricks purpur_block
        purpur_pillar quartz_block quartz_bricks quartz_pillar chiseled_quartz_block
        smooth_quartz obsidian netherrack nether_bricks cracked_nether_bricks
        chiseled_nether_bricks red_nether_bricks glowstone redstone_lamp barrel coal_block
        iron_block gold_block diamond_block emerald_block lapis_block redstone_block
        netherite_block snow_block clay terracotta nether_wart_block warped_wart_block""".split()
    for w in WOOD:
        vanilla += [f'{w}_planks',f'{w}_log',f'{w}_wood',f'stripped_{w}_log',f'stripped_{w}_wood']
    for w in ('crimson','warped'):
        vanilla += [f'{w}_planks',f'{w}_stem',f'{w}_hyphae',f'stripped_{w}_stem',f'stripped_{w}_hyphae']
    vanilla += 'bamboo_planks bamboo_mosaic bamboo_block stripped_bamboo_block'.split()
    for color in COLORS:
        vanilla += [f'{color}_{kind}' for kind in ('concrete','concrete_powder','wool','terracotta','glazed_terracotta')]
    for raw in ('iron','copper','gold'):
        vanilla += [f'raw_{raw}_block']
    for prefix in ('','exposed_','weathered_','oxidized_'):
        vanilla += [f'{prefix}cut_copper']
        vanilla += ['copper_block' if not prefix else prefix+'copper']
    vanilla += ['waxed_'+n for n in list(vanilla) if 'copper' in n and not n.startswith('raw_')]
    vanilla.extend(ORE_SKINS + LIT_ORE_SKINS)
    create = ['zinc_block','raw_zinc_block','brass_block','andesite_alloy_block','rose_quartz_block',
              'rose_quartz_tiles','small_rose_quartz_tiles','rose_quartz_lamp','industrial_iron_block','weathered_iron_block']
    for stone in ('granite','diorite','andesite','calcite','dripstone','deepslate','tuff',
                  'asurine','crimsite','limestone','ochrum','scoria','scorchia','veridium'):
        if stone in ('asurine','crimsite','limestone','ochrum','scoria','scorchia','veridium'):
            create.append(stone)
        create += [f'cut_{stone}',f'polished_cut_{stone}',f'cut_{stone}_bricks',
                   f'small_{stone}_bricks',f'{stone}_pillar', f'layered_{stone}']
    yield 'data/create/tags/block/pb_copycat_supported.json', {
        'values': sorted([f'minecraft:{name}' for name in vanilla]+[f'create:{name}' for name in create])}
    yield 'data/create/tags/block/copycat_allow.json', {'values':['minecraft:barrel']}
    yield 'data/create/tags/block/copycat_deny.json', {'values':['#minecraft:cauldrons','#minecraft:saplings','#minecraft:climbable']}
    yield 'data/minecraft/tags/block/mineable/pickaxe.json', None
    yield 'data/minecraft/tags/block/mineable/axe.json', None
    yield 'data/physblock/horizon/creative_tab/kinetics.json', None

def main():
    cli = argparse.ArgumentParser()
    cli.add_argument('--check', action='store_true')
    check = cli.parse_args().check
    for path, data in outputs():
        dst = ROOT / path
        if data is None:
            data = json.loads(dst.read_text()) if dst.exists() else {'values':[]}
            key = 'items' if 'creative_tab' in path else 'values'
            if 'creative_tab' in path or path.endswith('/axe.json'):
                add = ['create:copycat_panel','create:copycat_step']
            else:
                add = ['create:copycat_panel','create:copycat_step','create:copycat_base']
            data[key] += [x for x in add if x not in data[key]]
        generated = json.dumps(data, indent=2,ensure_ascii=False)+'\n'
        if check:
            if not dst.exists() or json.loads(dst.read_text()) != data:
                raise SystemExit(f'{path} is out of date')
        else:
            dst.parent.mkdir(exist_ok=True,parents=True)
            dst.write_text(generated)
    print('Copycat declarations and supported material tag verified.' if check else 'Generated copycat data.')

if __name__ == '__main__':
    main()
