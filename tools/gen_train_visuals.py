#!/usr/bin/env python3
"""Reference external Create bogey/sliding door partial models through cutout types."""
from gen_sliding_doors import write
from pathlib import Path
BOGEY=['bogey_frame','bogey_wheel','bogey_drive','bogey_drive_belt','bogey_drive_piston','bogey_drive_wheel','bogey_drive_wheel_pin']
def main():
    models = {part:f'create:block/track/bogey/{part}' for part in BOGEY}
    models['shaft']='create:block/shaft'
    for family in ('andesite','copper','brass','framed_glass','train'):
        for part in ('fold_left','fold_right') if family in ('andesite','copper') else ('block_bottom','block_top'):
            ident=f'{family}_door_{part}'
            models[ident]=f'create:block/{family}_door/{part}'
    for name,parent in models.items():
        write(f'assets/physblock/models/block/train_visual/{name}.json',{'parent': parent,'render_type':'minecraft:cutout_mipped'})
if __name__=='__main__':main()
