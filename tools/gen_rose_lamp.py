#!/usr/bin/env python3
"""Declare Create's functional rose quartz lamp; original model references stay in jar."""
import argparse
import json
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
ID = 'create:rose_quartz_lamp'
PREFIX = 'rose_quartz_lamp'

def data():
    yield f'data/create/horizon/block/{PREFIX}.json', {
        # Full cube is needed, but not vanilla redstone lamp's scheduled behaviour.
        'template':'minecraft:stone',
        'properties':{'hardness':0.3,'explosion_resistance':0.3,'requires_tool':False,
                      'map_color':42,'sounds':'minecraft:glass'},
        'state_properties':{p:{'type':'boolean'} for p in ('activate','powered','powering')},
        'default_state':{p:'false' for p in ('activate','powered','powering')},
        'state_light':{'properties':['powering'],'values':{'true':15,'false':0}},
    }
    yield f'assets/create/items/{PREFIX}.json',{'model':{'type':'minecraft:model','model':'create:item/'+PREFIX}}
    yield f'data/create/loot_table/blocks/{PREFIX}.json', {
        'type':'minecraft:block','pools':[{'rolls':1,'condition':{'type':'minecraft:survives_explosion'},
                         'entries':[{'type':'minecraft:item','name':ID}]}],
        'random_sequence':'create:blocks/'+PREFIX,
    }
    for path,k in (('data/minecraft/tags/block/mineable/pickaxe.json','values'),
                   ('data/physblock/horizon/creative_tab/kinetics.json','items')):
        doc=json.loads((ROOT/path).read_text())
        if ID not in doc[k]:
            doc[k].append(ID)
        yield path,doc

def main():
    cli=argparse.ArgumentParser()
    cli.add_argument('--check',action='store_true')
    for path,data_obj in data():
        out=ROOT/path
        if cli.parse_args().check:
            assert json.loads(out.read_text())==data_obj, path
        else:
            out.parent.mkdir(exist_ok=True,parents=True)
            tmp=out.with_suffix('.gen-tmp')
            tmp.write_text(json.dumps(data_obj,indent=2)+'\n')
            tmp.replace(out)
    print('Rose quartz lamp declarations verified.')
if __name__=='__main__':
    main()
