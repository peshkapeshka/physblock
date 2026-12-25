#!/usr/bin/env python3
"""Create MIT: AllBlocks.TOOLBOXES, AllShapes.TOOLBOX and ToolboxMenu."""
from pathlib import Path
import argparse,json
R=Path(__file__).resolve().parents[1]
COLORS="white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
def generated():
    ids=['create:'+c+'_toolbox' for c in COLORS]
    tab=R/'data/physblock/horizon/creative_tab/kinetics.json'
    t=json.loads(tab.read_text())
    t['items']=[s for s in t['items'] if s not in ids]
    i=t['items'].index('create:clipboard')
    t['items'][i:i]=ids
    yield tab,t
    for folder in ('item','block'):
        yield R/f'data/create/tags/{folder}/toolboxes.json',{'replace':False,'values':ids}
    yield R/'data/create/horizon/menu/toolbox.json',{'slots':32}
    for c,id in zip(COLORS,ids):
        name=id.split(':')[1]
        facing=['north','south','west','east']
        shapes={f:[[(1 if n<2 else 4)/16,0,(4 if n<2 else 1)/16,(15 if n<2 else 12)/16,9/16,(12 if n<2 else 15)/16]] for n,f in enumerate(facing)}
        mapcolor=json.loads((R/f'data/create/horizon/block/{c}_table_cloth.json').read_text())['properties']['map_color']
        yield R/f'data/create/horizon/block/{name}.json',{'template':'minecraft:heavy_core','properties':{'hardness':2.0,'explosion_resistance':2.0,'sounds':'minecraft:stripped_spruce_wood','map_color':mapcolor,'occludes':False,'requires_tool':False},'state_properties':{'facing':{'type':'enum','values':facing}},'default_state':{'facing':'north','waterlogged':'false'},'shapes':{'properties':['facing'],'values':shapes},'components':{'minecraft:rarity':'common'}}
        yield R/f'assets/create/items/{name}.json',{'model':{'type':'minecraft:model','model':'create:item/'+name}}
        yield R/f'data/create/loot_table/blocks/{name}.json',{'type':'minecraft:block','pools':[{'rolls':1,'entries':[{'type':'minecraft:item','name':id}],'conditions':[{'type':'minecraft:survives_explosion'}]}]}
if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--check',action='store_true')
    errors=[]
    for p,d in generated():
        if ap.parse_args().check:
            if not p.exists() or json.loads(p.read_text())!=d:errors.append(str(p))
        else:
            p.parent.mkdir(exist_ok=True,parents=True)
            p.write_text(json.dumps(d,indent=2)+'\n')
    if errors:raise SystemExit('mismatched: '+str(errors))
