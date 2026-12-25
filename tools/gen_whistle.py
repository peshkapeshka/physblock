"""Блоки парового свистка Create 6.0.10 (MIT) по AllShapes, AllBlocks и SharedProperties."""
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
sizes = ['small', 'medium', 'large']
directions = ['north', 'south', 'west', 'east']
shapes = ['single', 'double', 'double_connected']


def enum(values):
    return dict(type='enum', values=values)


def box(*coords):
    return [x / 16 for x in coords]


def wall_box(face, inset, depth):
    axis = 0 if face in ('east', 'west') else 2
    coords = [inset] * 3 + [16 - inset] * 3
    coords[axis], coords[axis + 3] = (0, depth) if face in ('west', 'north') else (16 - depth, 16)
    return box(*coords)


def write(directory, name, contents):
    (root / directory / (name + '.json')).write_text(json.dumps(contents, indent=2) + '\n')


def block(name, props, default, keys, values, item):
    write('data/create/horizon/block', name, dict(
        template='minecraft:glass', item=item,
        properties=dict(hardness=3., explosion_resistance=6., map_color=30, occludes=False,
                        requires_tool=True, sounds='minecraft:copper_block'),
        state_properties=props, default_state=default,
        shapes=dict(properties=keys, values=values, default=values[','.join(default[k] for k in keys)])))


base = {}
extension = {}
for size, inset in zip(sizes, (4, 3, 2)):
    pipe = box(inset, 3, inset, 16 - inset, 16, 16 - inset)
    for face in directions:
        base[f'{size},false,{face}'] = [pipe, box(1, 0, 1, 15, 3, 15), box(5, 0, 5, 11, 8, 11)]
        base[f'{size},true,{face}'] = [pipe, wall_box(face, 1, 3), wall_box(face, 5, 8)]
    for shape, height in zip(shapes, (10, 18, 16)):
        extension[f'{size},{shape}'] = [box(inset, 0, inset, 16 - inset, height, 16 - inset)]

block('steam_whistle', dict(facing=enum(directions), wall=dict(type='boolean'),
                            powered=dict(type='boolean'), size=enum(sizes)),
      dict(facing='north', wall='false', powered='false', size='medium'),
      ['size', 'wall', 'facing'], base, True)
block('steam_whistle_extension', dict(shape=enum(shapes), size=enum(sizes)),
      dict(shape='single', size='medium'), ['size', 'shape'], extension, False)
write('assets/create/items', 'steam_whistle', dict(model=dict(type='minecraft:model', model='create:item/steam_whistle')))
write('data/create/loot_table/blocks', 'steam_whistle', dict(type='minecraft:block', pools=[
    dict(rolls=1, entries=[dict(type='minecraft:item', name='create:steam_whistle')],
         conditions=[dict(condition='minecraft:survives_explosion')])]))
write('data/create/loot_table/blocks', 'steam_whistle_extension', dict(type='minecraft:block', pools=[]))
