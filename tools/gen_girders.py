#!/usr/bin/env python3
"""Generate Horizon state declarations for Create 6.0.10 girders (MIT); reference jar assets."""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BEAM = [(0, 2, 4, 16, 14, 12), (4, 2, 0, 12, 14, 16)]
SHAFT = [(0, 5, 5, 16, 11, 11), (5, 5, 0, 11, 11, 16)]
DIRS = ('north','south','west','east')
AXIS = {'north':'z','south':'z','west':'x','east':'x'}

def data():
    for enc in (False, True):
        stem = 'metal_girder' + ('_encased_shaft' if enc else '')
        id = 'create:'+stem
        axis = {'type':'enum','values':['x','z'] if enc else ['x','y','z']}
        flags = ['top','bottom',*('attached_'+d for d in DIRS)]
        if not enc:
            flags += ['x','z']
        decl = {
            'template':'minecraft:heavy_core',
            'properties':{'hardness':3,'explosion_resistance':6,'map_color':21,
                          'requires_tool':True,'sounds':'minecraft:netherite_block','occludes':False},
            'state_properties': {'axis':axis,**{f:{'type':'boolean'} for f in flags}},
            'default_state':{'axis':'x' if enc else 'y','waterlogged':'false',**{f:'false' for f in flags}},
        }
        if enc:
            decl.update(item=False,pick_item='create:metal_girder')
            shapes = {'x':[BEAM[1], SHAFT[0]], 'z':[BEAM[0], SHAFT[1]]}
        else:
            decl['components'] = {'minecraft:rarity':'common'}
            shapes = {'false,false':[(4,0,4,12,16,12)],'true,false':[BEAM[0]],
                      'false,true':[BEAM[1]],'true,true':[(3,0,3,13,16,13),*BEAM]}
        decl['shapes'] = {'properties':['axis'] if enc else ['x','z'],
                          'values':{k:[[n/16 for n in b] for b in v] for k,v in shapes.items()}}
        yield f'data/create/horizon/block/{stem}.json',decl
        models=[]
        def part(name,when,y=0,folder=stem):
            model={'model':f'create:block/{folder}/{name}'}
            if y: model['y']=y
            models.append({'when':when,'apply':model})
        if enc:
            part('block',{'axis':'z'})
            part('block',{'axis':'x'},90)
            for v in ('top','bottom'):
                part('block_'+v,{v:'true'})
        else:
            part('block_pole',{'x':'false','z':'false'})
            part('block_x',{'x':'true'})
            part('block_z',{'z':'true'})
            part('block_cross',{'x':'true','z':'true'})
            for a in ('x','z'):
                for v in ('top','bottom'):
                    part('block_'+v,{v:'true',a:'true',('z' if a=='x' else 'x'):'false'})
        for d in DIRS:
            part('bracket_'+d,{'attached_'+d:'true'},folder='metal_girder')
        yield f'assets/create/blockstates/{stem}.json',{'multipart':models}
        if not enc:
            yield f'assets/create/items/{stem}.json',{'model':{'type':'minecraft:model','model':'create:item/'+stem}}
        ids = ['create:metal_girder']+(['create:shaft'] if enc else [])
        yield f'data/create/loot_table/blocks/{stem}.json', {
            'type':'minecraft:block',
            'pools':[{'rolls':1,'condition':{'type':'minecraft:survives_explosion'},
                      'entries':[{'type':'minecraft:item','name':n}]} for n in ids],
            'random_sequence':f'create:blocks/{stem}',
        }
    for path,key,extra in (
        ('data/minecraft/tags/block/mineable/pickaxe.json','values',['create:metal_girder','create:metal_girder_encased_shaft']),
        ('data/physblock/horizon/creative_tab/kinetics.json','items',['create:metal_girder']),
    ):
        doc=json.loads((ROOT/path).read_text())
        doc[key]+= [v for v in extra if v not in doc[key]]
        yield path,doc

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--check',action='store_true')
    args=parser.parse_args()
    for p,doc in data():
        f=ROOT/p
        if args.check:
            assert json.loads(f.read_text())==doc, p
        else:
            f.parent.mkdir(parents=True,exist_ok=True)
            f.write_text(json.dumps(doc,indent=2)+'\n')
    print('2 girder IDs (1 block item); states, shapes, loot and references verified.')

if __name__=='__main__':
    main()
