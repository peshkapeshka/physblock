#!/usr/bin/env python3
"""Horizon state carrier for Create's hidden copycat bars model and supported panel specials."""
import argparse,json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
WOOD='oak spruce birch jungle acacia dark_oak mangrove cherry pale_oak crimson warped bamboo'.split()
COPPER=['copper','exposed_copper','weathered_copper','oxidized_copper']
def data():
    yield 'data/create/horizon/block/copycat_bars.json',{
        'template':'minecraft:stone','item':False,
        'properties':{'occludes':False},
        'state_properties':{'facing':{'type':'enum','values':['down','up','north','south','west','east']}},
        'default_state':{'facing':'up'},
    }
    yield 'data/create/tags/block/pb_copycat_panel_trapdoors.json',{'values':sorted(
        ['minecraft:'+n+'_trapdoor' for n in WOOD+['iron']+COPPER+['waxed_'+n for n in COPPER]]
        +['create:framed_glass_trapdoor','create:train_trapdoor'])}
    yield 'data/create/tags/block/pb_copycat_panel_bars.json',{'values':[
        'minecraft:iron_bars','create:andesite_bars','create:brass_bars','create:copper_bars']}
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--check',action='store_true')
    for name,data in data():
        f=ROOT/name
        if p.parse_args().check:
            assert json.loads(f.read_text())==data,name
        else:
            f.parent.mkdir(exist_ok=True,parents=True)
            f.write_text(json.dumps(data,indent=2)+'\n')
    print('23 panel trapdoors, four panel bar materials, hidden six-state bars model.')
