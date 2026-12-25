#!/usr/bin/env python3
"""Create 6.0.10 MIT: AllBlocks.TRACK, AllShapes, TrackShape, TrackVoxelShapes.
Only imported artwork: references to the external Create jar."""
from gen_sliding_doors import write, tag


def turn(boxes, n):
    for _ in range(n % 4):
        boxes = [(16-z1,y,x0,16-z0,v,x1) for x0,y,z0,x1,v,z1 in boxes]
    return boxes


def rect(x, z, X, Z):
    return {(a,b) for a in range(x,X,2) for b in range(z,Z,2)}


def cover(cells):
    # Union, not approximation: maximal rectangles of the exact x/z bitmap.
    xs=sorted({x for x,z in cells})
    zs=sorted({z for x,z in cells})
    cands=[]
    for i,x in enumerate(xs):
        span=set(zs)
        for X in xs[i:]:
            span &= {z for z in zs if (X,z) in cells}
            for z in sorted(span):
                if z-2 in span: continue
                end=z+2
                while end in span: end+=2
                r=rect(x,z,X+2,end)
                cands.append((r,(x,0,z,X+2,4,end)))
    result=[]; rem=set(cells)
    while rem:
        r,b=max(cands,key=lambda t:len(rem & t[0]))
        assert r & rem
        result.append(b);rem-=r
    assert len(result)<=16, result
    return result


def geometry():
    base=[(-14,0,0,30,4,16)]
    nd=set()
    for i in range(-12,13,2): nd |= rect(i,i,i+16,i+16)
    for i in [-20,20]: nd-=rect(i,i,i+16,i+16)
    for i in [-8,8]: nd|=rect(i,i,i+16,i+16)
    pd={(14-z,x) for x,z in nd}
    zo=rect(-14,0,30,16);xo=rect(0,-14,16,30)
    out={'none':[(0,0,0,16,4,16)],'zo':base,'xo':turn(base,1),'nd':cover(nd),'pd':cover(pd),
         'cr_o':base+turn(base,1),'cr_d':cover(pd|nd),'cr_ndx':cover(nd|xo),'cr_ndz':cover(nd|zo),
         'cr_pdx':cover(pd|xo),'cr_pdz':cover(pd|zo)}
    asc=[(-14,i,i,30,4+i,4+i) for i in range(0,13,2)]
    for i,f in enumerate('swne'):
        out['a'+f]=turn(asc,i)
        out['t'+f]=turn([(-14,0,0,30,4,24)],i)
    return out


def main():
    g=geometry()
    attr={'type':'enum','values':list(g)}
    write('data/create/horizon/block/track.json', {
        'template':'minecraft:heavy_core','state_properties':{'shape':attr,'turn':{'type':'boolean'}},
        'properties':{'map_color':6,'hardness':0.8,'explosion_resistance':0.8,'occludes':False,'sounds':'minecraft:iron_block','requires_tool':True,'push_reaction':'IMMOVEABLE'},
        'default_state':{'shape':'zo','turn':'false','waterlogged':'false'},
        'components':{'minecraft:rarity':'common'},
        'shapes':{'property':'shape','values':{k:[[v/16 for v in b] for b in boxes] for k,boxes in g.items()}},
        'collision_shapes':{'property':'shape','default':[[0,0,0,1,.125,1]],'values':{k:[] for k in g if k.startswith('a')}},
    })
    write('assets/create/items/track.json',{'model':{'type':'minecraft:model','model':'create:item/track'}})
    write('data/create/loot_table/blocks/track.json',{'type':'minecraft:block','pools':[{'rolls':1,'entries':[{'type':'minecraft:item','name':'create:track'}],'conditions':[{'type':'minecraft:survives_explosion'}]}]})
    for t in ('minecraft/tags/block/mineable/pickaxe','create/tags/block/tracks','create/tags/block/girdable_tracks','create/tags/item/tracks','c/tags/block/relocation_not_supported'):
        tag('data/'+t+'.json',['create:track'])
    tag("data/physblock/horizon/creative_tab/kinetics.json",['create:track'],'items')


if __name__=='__main__': main()
