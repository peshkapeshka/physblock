#!/usr/bin/env python3
"""Create 6.0.10, AllBlocks/TRACK_STATION/BOGEY, AllShapes, BuilderTransformers (MIT).
Refer to models from the external resource pack; do not redistribute them."""
from gen_sliding_doors import write, tag
def main():
    def boxes(b): return {'properties':[],'values':{},'default':[[v/16 for v in a] for a in b]}
    for name in ('track_station','small_bogey','large_bogey'):
        station=name=='track_station'
        shape=boxes([(0,0,0,16,2,16),(1,0,1,15,13,15)] if station else [(0,0,0,16,16,16)])
        block={'template':'minecraft:heavy_core','properties':{'hardness':3,'explosion_resistance':6,'map_color':34,'sounds':'minecraft:netherite_block','occludes':False,'requires_tool':True},
              'state_properties':{'assembling':{'type':'boolean'}} if station else {'axis':{'type':'enum','values':['x','z']}},
              'default_state':{'waterlogged':'false',**({'assembling':'false'} if station else {'axis':'x'})},'shapes':shape,'collision_shapes':shape}
        if not station: block.update(item=False,pick_item="create:railway_casing")
        else: block["components"]={"minecraft:rarity":"common"}
        write('data/create/horizon/block/'+name+'.json',block)
        write('data/create/loot_table/blocks/'+name+'.json',{'type':'minecraft:block','pools':[{'rolls':1,'conditions':[{'type':'minecraft:survives_explosion'}],'entries':[{'type':'minecraft:item','name':'create:'+('track_station' if station else 'railway_casing')}]}]})
    write('assets/create/items/track_station.json',{'model':{'type':'minecraft:model','model':'create:item/track_station'}})
    tag('data/minecraft/tags/block/mineable/pickaxe.json',['create:track_station','create:small_bogey','create:large_bogey'])
    tag('data/physblock/horizon/creative_tab/kinetics.json',['create:track_station'],'items')
if __name__=='__main__': main()
