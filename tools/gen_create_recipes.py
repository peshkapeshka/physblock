#!/usr/bin/env python3
"""Create 6.0.10-280 -> Horizon 26.3 original standard recipes and recipe-book unlocks.

Conversions are structural only: old ingredient records to ID/#tag values, and
the renamed recipe_unlocked criterion field. Machine recipes remain owned by the
processing port: this stage never emits a custom serializer or duplicate table.
"""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
NEOFORGE_SHA256 = '60077b308e9046ab9717c7ec8536299d166a8237de99229a8cc6dfb63cab1fca'
CREATE_SHA256 = '192c7b0be13f523dcec9a7a2393bbc2614c3c9bd3edb1f7720a97bcd4f0b87a7'
DEFAULT_CREATE = (Path.home() / '.gradle/caches/modules-2/files-2.1/com.simibubi.create'
                  / 'create-1.21.1/6.0.10-280/62c085fd48fc84b62f88d7bc98b7c4206492c080'
                  / 'create-1.21.1-6.0.10-280.jar')
NEOFORGE_CACHES = (Path.home() / '.gradle/caches/modules-2/files-2.1/net.neoforged/neoforge'
                   / '21.1.228')
DEFAULT_HORIZON = (Path.home() / '.local/share/horizon-launcher/versions'
                   / 'nightly-2026-11-22-2b77287/.local/horizon-client/26.3')
STANDARD = {
    'minecraft:crafting_shaped', 'minecraft:crafting_shapeless', 'minecraft:stonecutting',
    'minecraft:smithing_transform', 'minecraft:smelting', 'minecraft:blasting',
    'minecraft:campfire_cooking', 'minecraft:smoking',
}
INGREDIENT_FIELDS = ('ingredient', 'base', 'addition', 'template')
CONDITIONS = 'neoforge:conditions'
RECIPE_PREFIX = 'data/create/recipe/'
ADV_PREFIX = 'data/create/advancement/recipes/'
# Vanilla renamed the old iron chain on adding copper chains.
RENAMED_ITEMS = {'minecraft:chain': 'minecraft:iron_chain'}


def load_doc(path):
    return json.loads(path.read_bytes())


def json_out(val):
    return (json.dumps(val, ensure_ascii=False, indent=2) + '\n').encode()


def item_tags(root):
    for p in sorted(root.glob('data/*/tags/item/**/*.json')):
        path = p.relative_to(root).as_posix()
        _, ns, _, _, name = path.split('/', 4)
        yield f'{ns}:{name[:-5]}', path, load_doc(p)


def archive_tags(archive, namespaces):
    for path in sorted(archive.namelist()):
        if not path.startswith('data/') or '/tags/item/' not in path or not path.endswith('.json'):
            continue
        _, ns, _, _, name = path.split('/', 4)
        if ns in namespaces:
            yield f'{ns}:{name[:-5]}', path, json.loads(archive.read(path))


def identifiers(data):
    for element in data:
        if isinstance(element, str):
            yield element, True
        else:
            assert isinstance(element, dict) and set(element) <= {'id','required'}, element
            yield element['id'], element.get('required', True)


def declared_items(roots):
    for root in roots:
        for folder in sorted((root/'data').iterdir()):
            if not folder.is_dir():
                continue
            for kind in ('block', 'item'):
                prefix = folder / 'horizon' / kind
                for p in prefix.rglob('*.json'):
                    d = load_doc(p)
                    if kind == 'item' or d.get('item', True):
                        yield f'{folder.name}:{p.relative_to(prefix).as_posix()[:-5]}'


def usable_alternative(ingredient, item_ids, tags):
    refs = ingredient if isinstance(ingredient, list) else [ingredient]
    return any(tag_resolves(ref[1:], item_ids, tags) if ref.startswith('#') else ref in item_ids
               for ref in refs)


def tag_resolves(tag, item_ids, tags, seen=frozenset()):
    if tag in seen or tag not in tags:
        return False
    any_entry = False
    for ref, required in identifiers(tags[tag]['values']):
        good = (tag_resolves(ref[1:], item_ids, tags, seen | {tag})
                if ref.startswith('#') else ref in item_ids)
        if not good and required:
            return False
        any_entry |= good
    return any_entry


def ingredient(value):
    if isinstance(value, list):
        names = [ingredient(v) for v in value]
        if not names or any(not isinstance(v, str) for v in names):
            raise ValueError(f'unsupported alternatives: {value!r}')
        return names
    if not isinstance(value, dict) or len(value) != 1:
        raise ValueError(f'unknown original ingredient: {value!r}')
    if 'item' in value:
        return RENAMED_ITEMS.get(value['item'], value['item'])
    if 'tag' in value:
        return '#' + value['tag']
    raise ValueError(f'unknown original ingredient: {value!r}')


def convert(recipe):
    result = dict(recipe)
    result['result'] = dict(recipe['result'])
    out = result['result']['id']
    result['result']['id'] = RENAMED_ITEMS.get(out, out)
    for k in INGREDIENT_FIELDS:
        if k in recipe:
            result[k] = ingredient(recipe[k])
    if 'ingredients' in recipe:
        result['ingredients'] = [ingredient(v) for v in recipe['ingredients']]
    if 'key' in recipe:
        result['key'] = {k: ingredient(v) for k, v in recipe['key'].items()}
    return result


def recipe_refs(recipe):
    for field in INGREDIENT_FIELDS:
        if field in recipe:
            yield recipe[field]
    yield from recipe.get('ingredients', [])
    yield from recipe.get('key', {}).values()


def recipe_unlocked(advancement):
    # The generated Upgrade Aquatic alternate uses three adjacent slashes
    # in both advancement references; its actual original jar entry is
    # data/create/recipe/crafting/tree_fertilizer.json. Normalize this exact
    # known path, retaining the original advancement itself and its gate.
    aliases = {'create:crafting///tree_fertilizer': 'create:crafting/tree_fertilizer'}
    for criterion in advancement['criteria'].values():
        if criterion['trigger'] == 'minecraft:recipe_unlocked':
            cond = criterion['conditions']
            original = cond.pop('recipe')
            cond['recipes'] = aliases.get(original, original)
    rewards = advancement.get('rewards', {})
    if 'recipes' in rewards:
        rewards['recipes'] = [aliases.get(r, r) for r in rewards['recipes']]
    return advancement


def merge(original, existing):
    merged = dict(existing)
    values = merged['values'] = list(existing.get('values', []))
    for entry in original['values']:
        if entry not in values:
            values.append(entry)
    return merged


def outputs(create, neoforge, horizon, target, deps):
    assets = json.loads((horizon/'items.json').read_bytes())
    items = set(assets) | set(declared_items([target, *deps]))
    vanilla_tags = {tag: d for tag, _, d in item_tags(horizon)}
    projectags = {tag: (path, d) for tag, path, d in item_tags(target)}
    dependency_tags = {tag: d for dep in deps for tag, _, d in item_tags(dep)}
    available = dict(vanilla_tags) | dependency_tags | {tag: d for tag, (_, d) in projectags.items()}
    sources = {tag: (path, d) for tag, path, d in archive_tags(neoforge, {'c'})}
    sources.update({tag: (path, d) for tag, path, d in archive_tags(create, {'create'})})
    original = [(path, json.loads(create.read(path))) for path in sorted(create.namelist())
                if path.startswith(RECIPE_PREFIX) and path.endswith('.json')]
    converted = [(path, convert(d)) for path, d in original if d['type'] in STANDARD]
    needed = {r[1:] for _, recipe in converted for i in recipe_refs(recipe)
              for r in (i if isinstance(i, list) else [i]) if r.startswith('#')}
    files, pending = {}, {}
    seen = set()
    while needed:
        tag = min(needed)
        needed.remove(tag)
        if tag in seen:
            continue
        seen.add(tag)
        if tag in sources:
            path, orig = sources[tag]
            # Preserve an existing mod's members while completing all of the
            # official required set. External Forge fallbacks remain optional.
            existing = projectags.get(tag, ('', {}))[1]
            combined = merge(orig, existing)
            before = available.get(tag, {})
            available[tag] = merge(combined, dict(before, values=list(before.get('values', []))))
            if combined != existing:
                files[path] = json_out(combined)
        if tag in available:
            for key, required in identifiers(available[tag]['values']):
                if key.startswith('#') and (required or key[1:] in available):
                    needed.add(key[1:])
    included = {}
    for path, recipe in converted:
        gates = recipe.get(CONDITIONS, [])
        remote = set()
        for condition in gates:
            if (set(condition) != {'type','modid'} or condition['type'] != 'neoforge:mod_loaded'):
                raise ValueError(f'unsupported standard-recipe condition in {path}: {condition}')
            remote.add(condition['modid'])
        # Validate the item identities that are intentionally external against
        # the gated namespaces, not against the currently installed profile.
        relevant = set()
        if remote:
            relevant.update(ref for tag in available.values()
                            for ref, _ in identifiers(tag['values'])
                            if not ref.startswith('#') and ref.split(':')[0] in remote)
        resolved_items = items | relevant if relevant else items
        missing = []
        result = recipe['result']['id']
        if result not in items and result.split(':')[0] not in remote:
            missing.append(result)
        for i in recipe_refs(recipe):
            if usable_alternative(i, resolved_items, available):
                continue
            refs = i if isinstance(i,list) else [i]
            if remote and all(ref.split(':')[0].lstrip('#') in remote for ref in refs):
                # It is intentionally not resolvable without the original mod;
                # the native NeoForge admission gate stays in the output.
                continue
            missing.extend(refs)
        if missing:
            pending[path] = sorted(set(missing))
            continue
        files[path] = json_out(recipe)
        included['create:'+path.removeprefix(RECIPE_PREFIX).removesuffix('.json')] = recipe
    unlocks = 0
    for path in sorted(create.namelist()):
        if not path.startswith(ADV_PREFIX) or not path.endswith('.json'):
            continue
        advancement = recipe_unlocked(json.loads(create.read(path)))
        reward, = advancement['rewards']['recipes']
        if reward not in included:
            continue
        assert advancement.get(CONDITIONS, []) == included[reward].get(CONDITIONS, []), path
        files[path] = json_out(advancement)
        unlocks += 1
    assert len(original) == 1884 and len(converted) == 1048
    assert len(included) == unlocks
    return files, pending, Counter(r['type'] for r in included.values())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--create', default=DEFAULT_CREATE, type=Path)
    parser.add_argument('--neoforge', type=Path, default=next(
        iter(sorted(NEOFORGE_CACHES.glob('*/neoforge-21.1.228-universal.jar'))), None))
    parser.add_argument('--horizon-data', default=DEFAULT_HORIZON, type=Path)
    parser.add_argument('--root', default=ROOT, type=Path)
    parser.add_argument('--content', default=[], action='append', type=Path,
                        help='Additional admitted project roots, read only; prefer an integrated candidate')
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--report', type=Path)
    args = parser.parse_args()
    if args.neoforge is None:
        parser.error('NeoForge 21.1.228 universal jar not found; pass --neoforge')
    digest = hashlib.sha256(args.create.read_bytes()).hexdigest()
    if digest != CREATE_SHA256:
        parser.error(f'expected exact Create 6.0.10-280 binary jar (SHA-256 {CREATE_SHA256}), got {digest}')
    if hashlib.sha256(args.neoforge.read_bytes()).hexdigest() != NEOFORGE_SHA256:
        parser.error('expected exact NeoForge 21.1.228 universal jar for the common-tag memberships')
    with ZipFile(args.create) as create, ZipFile(args.neoforge) as neoforge:
        files, pending, types = outputs(create, neoforge, args.horizon_data, args.root, args.content)
    report = {'types': dict(types), 'unresolved': pending,
              'recipes': sum(types.values()), 'unlocks': sum(types.values()),
              'original_standard': 1048, 'original_processing_excluded': 836}
    print(json.dumps(report, ensure_ascii=False, indent=2))
    if args.report:
        args.report.write_bytes(json_out(report))
    # The old generated native files must not survive when content disappears.
    # This tool only owns original standard paths found in the input jar.
    deleted = []
    with ZipFile(args.create) as create:
        for path in create.namelist():
            if not path.startswith((RECIPE_PREFIX, ADV_PREFIX)) or not path.endswith('.json'):
                continue
            if path not in files and (args.root/path).is_file():
                if path.startswith(RECIPE_PREFIX) and json.loads(create.read(path)).get('type') not in STANDARD:
                    continue
                deleted.append(path)
    if deleted:
        parser.error('these previous generated entries are now unresolved; review and remove them explicitly:\n'
                     + '\n'.join(deleted))
    differing = []
    for name, payload in files.items():
        path = args.root/name
        if args.check:
            if not path.is_file() or path.read_bytes() != payload:
                differing.append(name)
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(payload)
    if differing:
        parser.error('generated data missing/outdated:\n'+'\n'.join(differing))


if __name__ == '__main__':
    main()
