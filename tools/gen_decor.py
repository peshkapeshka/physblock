#!/usr/bin/env python3
"""Generate Horizon declarations for Create's building palette, never copy jar assets.
Source: AllPaletteStoneTypes/PalettesVariantEntry/PaletteBlock{Pattern,Partial},
AllPaletteBlocks/WindowGen/MetalBarsGen, AllBlocks/BuilderTransformers,
CopperBlockSet, Create 6.0.10 (MIT). Shapes and base behaviours use vanilla templates.
"""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile
from gen_materials import DEFAULT_JAR

ROOT = Path(__file__).resolve().parents[1]
DIGEST = "62c085fd48fc84b62f88d7bc98b7c4206492c080"
MC = 'minecraft:'
CR = 'create:'
# (stone sound copied from, hardness, blast resistance, map colour); Properties.ofFullCopy.
STONES = {
    'granite': ('granite', 1.5, 6, 10), 'diorite': ('diorite', 1.5, 6, 14),
    'andesite': ('andesite', 1.5, 6, 11), 'calcite': ('calcite', 0.75, 0.75, 36),
    'dripstone': ('dripstone_block', 1.5, 1, 48), 'deepslate': ('deepslate', 3, 6, 59),
    'tuff': ('tuff', 1.5, 6, 43), 'asurine': ('deepslate', 1.25, 6, 25),
    'crimsite': ('deepslate', 1.25, 6, 28), 'limestone': ('sandstone', 1.25, 0.8, 2),
    'ochrum': ('calcite', 1.25, 0.75, 40), 'scoria': ('blackstone', 1.5, 6, 26),
    'scorchia': ('blackstone', 1.5, 6, 43), 'veridium': ('tuff', 1.25, 6, 55),
}
WINDOWS = dict(oak=13,spruce=34,birch=2,jungle=10,acacia=15,dark_oak=26,
               mangrove=28,crimson=53,warped=56,cherry=36,bamboo=18,ornate_iron=44,
               industrial_iron=21,weathered_iron=44)
PHASES = ('', 'exposed_', 'weathered_', 'oxidized_')
HIDDEN={'create:refined_radiance_casing','create:shadow_steel_casing'}
ROOF = ('copper_shingles','copper_shingle_slab','copper_shingle_stairs',
        'copper_tiles','copper_tile_slab','copper_tile_stairs')

def declare(template, **props):
    return {'template': MC + template, **({'properties': props} if props else {})}

def blocks():
    for i,(s,(sound,hard,res,color)) in enumerate(STONES.items()):
        p = dict(hardness=hard, explosion_resistance=res, map_color=color,
                 sounds=MC+sound, requires_tool=True)
        if i >= 7:
            yield s, declare('stone', **p)
        for pattern in (f'cut_{s}', f'polished_cut_{s}', f'cut_{s}_bricks', f'small_{s}_bricks'):
            yield pattern, declare('stone', **p)
            for part,template in [('stairs','stone_stairs'),('slab','stone_slab'),('wall','cobblestone_wall')]:
                yield f'{pattern.removesuffix("s")}_{part}', declare(template, **p)
        yield 'layered_'+s, declare('stone', **p)
        pillar = declare('quartz_pillar', **p)
        pillar['state_properties'] = {k:{'type':'boolean'} for k in ('north','south','east','west')}
        pillar['default_state'] = {k:'false' for k in pillar['state_properties']}
        yield s+'_pillar', pillar
    for name,color in [('tiled_glass',0), ('framed_glass',0),('horizontal_framed_glass',0),
                       ('vertical_framed_glass',0), *((s+'_window',c) for s,c in WINDOWS.items())]:
        yield name,declare('glass', map_color=color)
        yield name+'_pane', declare('glass_pane', map_color=color)
    for wax in ('','waxed_'):
        for stage in PHASES:
            for n in ROOF:
                base='cut_copper'
                if n.endswith('_slab'): base += '_slab'
                if n.endswith('_stairs'): base += '_stairs'
                yield wax+stage+n,declare(wax+stage+base)
    for family,color in [('andesite',11),('brass',40),('copper',15)]:
        yield family+'_ladder',declare('ladder',sounds=MC+'copper_block',map_color=color)
        yield family+'_bars',declare('iron_bars',sounds=MC+'copper_block',map_color=color)
    for s,t,color in [('zinc_block','iron_block',61),('raw_zinc_block','raw_gold_block',61),
                      ('brass_block','iron_block',40),('andesite_alloy_block','andesite',11),
                      ('zinc_ore','gold_ore',6),('deepslate_zinc_ore','deepslate_gold_ore',11)]:
        yield s,declare(t,map_color=color,requires_tool=True)
    for s in ('industrial_iron_block','weathered_iron_block'):
        yield s,declare('gold_block',sounds=MC+'netherite_block',map_color=21)
    yield 'rose_quartz_block',declare('quartz_pillar',hardness=1.5,explosion_resistance=1.5,
                                      sounds=MC+'deepslate',map_color=42,requires_tool=True)
    for s in ('rose_quartz_tiles','small_rose_quartz_tiles'):
        yield s,declare('stone',hardness=3,explosion_resistance=6,sounds=MC+'deepslate',map_color=42,requires_tool=True)
    for n,sound in [('wooden_bracket','scaffolding'),('metal_bracket','netherite_block')]:
        block=declare('stone',hardness=0,explosion_resistance=0,sounds=MC+sound,requires_tool=False,map_color=0)
        block['state_properties']={'axis_along_first':{'type':'boolean'},'facing':{'type':'enum','values':['down','up','north','south','west','east']},'type':{'type':'enum','values':['pipe','cog','shaft']}}
        block['default_state']={'axis_along_first':'true','facing':'down','type':'pipe'}
        yield n,block
    for n,color,sound,light in [('shadow_steel_casing',29,'oak_planks',0),('refined_radiance_casing',8,'oak_planks',12),('railway_casing',45,'netherite_block',0)]:
        yield n,declare('andesite',sounds=MC+sound,map_color=color,light=light)
    for n in ('cardboard_block','bound_cardboard_block'):
        block=declare('oak_planks',hardness=0.2,explosion_resistance=0.2,map_color=26,sounds=MC+'chiseled_bookshelf')
        block['state_properties']={'axis':{'type':'enum','values':['x','z']}}
        block['default_state']={'axis':'x'}
        block['components']={MC+'cooking_fuel':{'burn_time':4000,'speed_multiplier':1.0}}
        yield n,block
    yield 'train_trapdoor',declare('iron_trapdoor',hardness=3,explosion_resistance=6,sounds=MC+'netherite_block',map_color=45)
    yield 'framed_glass_trapdoor',declare('iron_trapdoor',hardness=3,explosion_resistance=6,
                                          sounds=MC+'glass',map_color=0,occludes=False)

def loot(n):
    item = {'type':MC+'item','name':CR+n}
    pool = {'rolls':1,'entries':[item]}
    if n.endswith('_slab'):
        item['modifier'] = [
            {'type':MC+'set_count', 'count':2,
             'condition':{'type':MC+'match_block','blocks':CR+n,'state':{'type':'double'}}},
            {'type':MC+'explosion_decay'}]
    elif n.endswith(('glass','_pane','_window')):
        pool['condition'] = MC+'tool/can_silk_touch'
    elif n=='bound_cardboard_block':
        silk=MC+'tool/can_silk_touch'
        survives={'type':MC+'survives_explosion'}
        item['condition']=silk
        pool['entries']=[{'type':MC+'alternatives','children':[item,{'type':MC+'item','name':MC+'string','condition':survives}]}]
        second={'rolls':1,'condition':{'type':MC+'all_of','terms':[{'type':MC+'inverted','term':silk},survives]},'entries':[{'type':MC+'item','name':CR+'cardboard_block'}]}
        return {'type':MC+'block','pools':[pool,second],'random_sequence':CR+'blocks/'+n}
    elif n.endswith('_ore'):
        item['condition'] = MC+'tool/can_silk_touch'
        pool['entries'] = [{'type':MC+'alternatives','children':[item,
            {'type':MC+'item','name':'create:raw_zinc','modifier':[
             {'type':MC+'apply_bonus','enchantment':MC+'fortune','formula':MC+'ore_drops'},
             {'type':MC+'explosion_decay'}]}]}]
    else:
        pool['condition'] = {'type':MC+'survives_explosion'}
    return {'type':MC+'block','pools':[pool],'random_sequence':CR+'blocks/'+n}

def read_or(name, default):
    path = ROOT / name
    return json.loads(path.read_text()) if path.exists() else default

def outputs(z):
    names = {**dict(blocks())}
    ids = {CR+n for n in names}; zpaths=set(z.namelist())
    lang=json.loads(z.read('assets/create/lang/ru_ru.json'))
    for n,block in names.items():
        assert 'block.create.'+n in lang, n
        for template in ['assets/create/models/item/{}.json','assets/create/blockstates/{}.json',
                         'data/create/loot_table/blocks/{}.json']:
            assert template.format(n) in zpaths, template.format(n)
        yield f'data/create/horizon/block/{n}.json',block
        yield f'assets/create/items/{n}.json',{'model':{'type':MC+'model','model':CR+'item/'+n}}
        yield f'data/create/loot_table/blocks/{n}.json',loot(n)
    for path in sorted(zpaths):
        if not (path.startswith('data/') and any(t in path for t in ('/tags/item/','/tags/block/')) and path.endswith('.json')):
            continue
        source=json.loads(z.read(path))['values']
        members=[s for s in source if isinstance(s,str) and
                 (s in ids or ('/stone_types/' in path and s.startswith(MC)))]
        if not members: continue
        doc=read_or(path,{'values':[]})
        doc['values'].extend(v for v in members if v not in doc['values'])
        yield path,doc
    for name,field in [('waxables','waxed'),('oxidizables','next_oxidation_stage')]:
        path=f'data/neoforge/data_maps/block/{name}.json'
        new={(CR+stage+n):{field:CR+('waxed_'+stage if name=='waxables' else PHASES[i+1])+n}
             for i,stage in enumerate(PHASES if name=='waxables' else PHASES[:-1]) for n in ROOF}
        assert all(json.loads(z.read(path))['values'].get(k)==v for k,v in new.items())
        doc=read_or(path,{'values':{}})
        doc['values'].update(new)
        yield path,doc
    path='data/neoforge/data_maps/block/flammable.json'
    doc=read_or(path,{'values':{}})
    for n in ('cardboard_block','bound_cardboard_block'):
        doc['values'][CR+n]={'ignite_odds':100,'burn_odds':20}
    yield path,doc
    tab_path='data/physblock/horizon/creative_tab/kinetics.json'
    doc=read_or(tab_path,None)
    doc['items'].extend(CR+n for n in names if CR+n not in HIDDEN and CR+n not in doc['items'])
    yield tab_path,doc

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--jar',type=Path,default=DEFAULT_JAR)
    p.add_argument('--check',action='store_true')
    a=p.parse_args()
    if hashlib.sha1(a.jar.read_bytes()).hexdigest()!=DIGEST:
        p.error('Expected Create 1.21.1 6.0.10-280')
    with ZipFile(a.jar) as z:
        files=dict(outputs(z))
    stale=[]
    for name,doc in files.items():
        path=ROOT/name
        if path.exists() and json.loads(path.read_text())==doc: continue
        if a.check: stale.append(name)
        else:
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_text(json.dumps(doc,indent=2,ensure_ascii=False)+'\n')
    if stale:p.exit(1,'Out of date:\n'+'\n'.join(stale)+'\n')
    print(f'{len(dict(blocks()))} block IDs; {len(files)} declarations, references and data files checked')

if __name__=='__main__':
    main()
