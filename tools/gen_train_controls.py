#!/usr/bin/env python3
"""Create AllBlocks.TRAIN_CONTROLS, ControlsBlock, AllShapes (MIT). External model references."""
from gen_track import turn
from gen_sliding_doors import write, tag

def main():
    sides=['north','east','south','west']
    def shapes(boxes):
        return {'property':'facing','values':{s:[[v/16 for v in b] for b in turn(boxes,(4-i)%4)] for i,s in enumerate(sides)}}
    floor=(0,0,4,16,2,16)
    main=(0,0,6,16,16,16)
    write('data/create/horizon/block/controls.json',{
      'template':'minecraft:heavy_core','properties':{'hardness':3,'explosion_resistance':6,'map_color':36,'occludes':False,
      'sounds':'minecraft:netherite_block','requires_tool':True},
      'state_properties':{'facing':{'type':'enum','values':sides},'open':{'type':'boolean'},'virtual':{'type':'boolean'}},
      'default_state':{'facing':'north','open':'false','virtual':'false','waterlogged':'false'},
      'components':{'minecraft:rarity':'common'},'shapes':shapes([main,floor]),'collision_shapes':shapes([main]),
    })
    write('assets/create/items/controls.json',{'model':{'type':'minecraft:model','model':'create:item/controls'}})
    write('data/create/loot_table/blocks/controls.json',{'type':'minecraft:block','pools':[{'rolls':1,'conditions':[{'type':'minecraft:survives_explosion'}],'entries':[{'type':'minecraft:item','name':'create:controls'}]}]})
    tag('data/minecraft/tags/block/mineable/pickaxe.json',['create:controls'])
    tag('data/physblock/horizon/creative_tab/kinetics.json',['create:controls'],'items')
if __name__=='__main__': main()
