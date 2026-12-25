import json, os, sys
from pathlib import Path
C = os.path.expanduser('~/.local/share/horizon/.horizon-cache/mod-content/ffac280eb14f7c95')
P = Path(__file__).resolve().parents[1]
reg = json.load(open(C + '/command-registries.json'))
tags = set(reg['item_tags'])
for path in (P / 'data').glob('*/tags/item/**/*.json'):
    namespace, _, _, *parts = path.relative_to(P / 'data').with_suffix('').parts
    tags.add(namespace + ':' + '/'.join(parts))
inv = json.load(open(C + '/creative-inventory.json'))
keys = {'minecraft:building_blocks': 'itemGroup.buildingBlocks', 'minecraft:colored_blocks': 'itemGroup.coloredBlocks',
        'minecraft:natural_blocks': 'itemGroup.natural', 'minecraft:functional_blocks': 'itemGroup.functional',
        'minecraft:redstone_blocks': 'itemGroup.redstone', 'minecraft:tools_and_utilities': 'itemGroup.tools',
        'minecraft:combat': 'itemGroup.combat', 'minecraft:food_and_drinks': 'itemGroup.foodAndDrink',
        'minecraft:ingredients': 'itemGroup.ingredients', 'minecraft:spawn_eggs': 'itemGroup.spawnEggs'}
import re
tabs = []
members = {}
for t in inv['tabs']:
    if t['id'] not in keys or t['type'] != 'CATEGORY':
        continue
    bit = len(tabs)
    tabs.append((t['id'], keys[t['id']]))
    for s in t['items']:
        m = re.search(r'id:"([^"]+)"', s)
        members.setdefault(m.group(1), 0)
        members[m.group(1)] |= 1 << bit
pb = json.loads((P / 'data/physblock/horizon/creative_tab/kinetics.json').read_text())
bit = len(tabs)
tabs.append(('physblock:kinetics', '=' + pb['title']))
for i in pb['items']:
    members.setdefault(i, 0)
    members[i] |= 1 << bit
levels = []
d = C + '/data/minecraft/enchantment'
for f in sorted(os.listdir(d)):
    j = json.load(open(d + '/' + f))
    levels.append(('minecraft:' + f[:-5], j['max_level']))
o = ['//! Create (MIT) — AllCreativeModeTabs.',
     '//! Создано tools/filterdata.py из данных игры: теги предметов, состав творческих вкладок,',
     '//! наибольшие уровни чар (атрибуты фильтра атрибутов). Не править руками.', '',
     'pub(crate) const ITEM_TAGS: &[&str] = &[']
o += ['    "%s",' % t for t in sorted(tags)]
o += ['];', '', '/// (вкладка, ключ названия; `=` — название как есть).', 'pub(crate) const TABS: &[(&str, &str)] = &[']
o += ['    ("%s", "%s"),' % t for t in tabs]
o += ['];', '', '/// Предмет → маска вкладок `TABS`, по возрастанию id.', 'pub(crate) const TAB_ITEMS: &[(&str, u16)] = &[']
o += ['    ("%s", %d),' % (k, members[k]) for k in sorted(members)]
o += ['];', '', 'pub(crate) const MAX_LEVELS: &[(&str, u32)] = &[']
o += ['    ("%s", %d),' % l for l in levels]
o += ['];', '']
open(sys.argv[1], 'w').write('\n'.join(o))
print(len(tags), len(tabs), len(members), len(levels))
