#!/usr/bin/env python3
"""Create 6.0.10 bells and AllShapes, using vanilla attachment behavior and original jar models."""
import argparse,json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
BBOX={
 'floor':[(0,0,5,16,11,11),(3,1,3,13,13,13)],
 'ceiling':[(0,5,5,16,16,11),(3,1,3,13,13,13)],
 'single_wall':[(5,5,8,11,11,16),(3,1,3,13,13,13)],
 'double_wall':[(5,5,0,11,11,16),(3,1,3,13,13,13)],
}
def orient(b,d):
    x,y,z,X,Y,Z=b
    if d=='east':return z,y,16-X,Z,Y,16-x
    if d=='west':return 16-Z,y,x,16-z,Y,X
    if d=='north':return 16-X,y,16-Z,16-x,Y,16-z
    return b

def data():
    ids=[]
    for color,name in [(30,'peculiar_bell'),(2,'haunted_bell')]:
        id='create:'+name
        ids.append(id)
        yield f'data/create/horizon/block/{name}.json', {
            'template':'minecraft:bell',
            'properties':{'hardness':3,'explosion_resistance':6,'map_color':color,
                          'sounds':'minecraft:anvil','requires_tool':True,'occludes':False,'push_reaction':'POPPED'},
            'shapes':{'properties':['attachment','facing'],'values':{
                f'{a},{d}':[[n/16 for n in orient(b,d)] for b in bb]
                for a,bb in BBOX.items() for d in ('north','south','west','east')}},
        }
        yield f'assets/create/items/{name}.json',{'model':{'type':'minecraft:model','model':'create:item/'+name}}
        yield f'data/create/loot_table/blocks/{name}.json', {
            'type':'minecraft:block','pools':[{'rolls':1,'condition':{'type':'minecraft:survives_explosion'},
                                             'entries':[{'type':'minecraft:item','name':id}]}],
            'random_sequence':'create:blocks/'+name,
        }
    for path,key in (('data/minecraft/tags/block/mineable/pickaxe.json','values'),
                    ('data/physblock/horizon/creative_tab/kinetics.json','items'),
                    ('data/create/tags/block/brittle.json','values'),
                    ('data/create/tags/item/contraption_controlled.json','values')):
        f=ROOT/path
        d=json.loads(f.read_text()) if f.exists() else {key:[]}
        d[key]+=[x for x in ids if x not in d[key]]
        yield path,d

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--check',action='store_true')
    check=parser.parse_args().check
    for path,d in data():
        f=ROOT/path
        if check:
            assert json.loads(f.read_text())==d,path
        else:
            f.parent.mkdir(exist_ok=True,parents=True)
            t=f.with_suffix('.stage')
            t.write_text(json.dumps(d,indent=2)+'\n')
            t.replace(f)
    print('Two Create bells: 32 states each, 16 attachment poses, named items and loot.')
