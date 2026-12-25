#!/usr/bin/env python3
"""Create's mysterious cuckoo clock declarative data (MIT), no recipe or copied assets."""
import json
from pathlib import Path
import argparse
ROOT=Path(__file__).resolve().parents[1]
NAME='mysterious_cuckoo_clock'
ID='create:'+NAME
def data():
    yield f'data/create/horizon/block/{NAME}.json',{
        'template':'minecraft:oak_planks',
        'properties':{'hardness':2,'explosion_resistance':6,'requires_tool':False,'map_color':40,'sounds':'minecraft:spruce_planks','occludes':False},
        'state_properties':{'facing':{'type':'enum','values':['north','south','west','east']}},
        'default_state':{'facing':'north'},
        'shapes':{'properties':[],'values':{},'default':[[1/16,0,1/16,15/16,19/16,15/16]]},
    }
    yield f'assets/create/items/{NAME}.json',{'model':{'type':'minecraft:model','model':'create:item/'+NAME}}
    yield f'data/create/loot_table/blocks/{NAME}.json', {
        'type':'minecraft:block','pools':[{'rolls':1,'condition':{'type':'minecraft:survives_explosion'},
                                         'entries':[{'type':'minecraft:item','name':ID}]}],
        'random_sequence':'create:blocks/'+NAME,
    }
    yield 'data/create/damage_type/cuckoo_surprise.json', {'exhaustion':0.1,'message_id':'create.cuckoo_surprise','scaling':'always'}
    p='data/minecraft/tags/damage_type/is_explosion.json'
    d=json.loads((ROOT/p).read_text()) if (ROOT/p).exists() else {'values':[]}
    if 'create:cuckoo_surprise' not in d['values']:d['values'].append('create:cuckoo_surprise')
    yield p,d
    for p,k in (('data/minecraft/tags/block/mineable/axe.json','values'),('data/minecraft/tags/block/mineable/pickaxe.json','values'),('data/physblock/horizon/creative_tab/kinetics.json','items')):
        d=json.loads((ROOT/p).read_text())
        if ID not in d[k]:d[k].append(ID)
        yield p,d
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--check',action='store_true')
    check=p.parse_args().check
    for path,d in data():
        f=ROOT/path
        if check:
            assert json.loads(f.read_text())==d,path
        else:
            f.parent.mkdir(parents=True,exist_ok=True)
            t=f.with_suffix('.stage')
            t.write_text(json.dumps(d,indent=2)+'\n')
            t.replace(f)
    print('Mysterious cuckoo clock declarations verified.')
