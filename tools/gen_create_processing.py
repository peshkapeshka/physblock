#!/usr/bin/env python3
"""Original Create recipes for machine families already backed by native processors."""
import argparse
from collections import Counter
import hashlib
from pathlib import Path
from zipfile import ZipFile
import json

from gen_create_recipes import (ROOT, DEFAULT_CREATE, CREATE_SHA256, DEFAULT_HORIZON,
    RECIPE_PREFIX, CONDITIONS, declared_items, ingredient, json_out, RENAMED_ITEMS,
    NEOFORGE_CACHES, NEOFORGE_SHA256, archive_tags, item_tags, identifiers, merge)

# Types recognized by the explicitly registered Rust processing table. No
# other Java recipes are installed without a working native machine consumer.
TYPES = {
    "create:pressing": 43, "create:haunting": 22, "create:milling":246,
    "create:crushing":211, "create:splashing":52, "create:cutting":32,
    "create:mixing":14, "create:compacting":7, "create:deploying":167,
    "create:item_application":8, "create:sandpaper_polishing":1,
    "create:filling":19,"create:emptying":5,
}
# Validation only; the upstream runtime gates remain unmodified. Ars Elemental
# cannot load without Ars Nouveau (Ars-Elemental / 1.21 / META-INF/neoforge.mods.toml).
DEPENDENCIES = {'ars_elemental': {'ars_nouveau'}}
SINGLE = {"create:pressing", "create:haunting", "create:milling", "create:crushing",
          "create:splashing", "create:cutting", "create:sandpaper_polishing", "create:emptying"}
BASIN = {"create:mixing", "create:compacting", "create:filling"}

def item_ingredient(ing):
    if isinstance(ing, dict) and ing.get('type') == 'neoforge:block_tag':
        if set(ing) != {'type','tag'}:
            raise ValueError(ing)
        # The basin projects the loaded native block tag to its block items.
        return dict(ing, tag={'minecraft:convertable_to_mud': 'minecraft:convertible_to_mud'}.get(ing['tag'], ing['tag']))
    if isinstance(ing, dict) and 'amount' in ing:
        if ing.get('type')=='neoforge:components' and set(ing)=={'type','amount','fluids','components'}:
            return {'fluid':ing['fluids'],'amount':ing['amount'],'components':ing['components']}
        if (ing.get('type') == 'neoforge:single' and set(ing) == {'type','amount','fluid'}
                or ing.get('type') == 'neoforge:tag' and set(ing) == {'type','amount','tag'}):
            # Native basin decoder consumes this schema, not a Java serializer.
            return {k:v for k,v in ing.items() if k!='type'}
        raise ValueError(f'unsupported fluid ingredient: {ing}')
    if isinstance(ing, dict) and ing.get('type') == 'neoforge:compound':
        if set(ing) != {'type','ingredients'}:
            raise ValueError(ing)
        return item_ingredient(ing['ingredients'])
    if isinstance(ing,list):
        result=[]
        for part in ing:
            part=item_ingredient(part)
            result.extend(part if isinstance(part,list) else [part])
        if not result:
            raise ValueError(ing)
        return list(dict.fromkeys(result))
    return ingredient(ing)

def validate_gates(gates):
    for c in gates:
        if c.get('type') == 'neoforge:mod_loaded' and set(c)=={'type','modid'}:
            if not isinstance(c['modid'],str):
                raise ValueError(c)
        elif c.get('type') == 'neoforge:tag_empty' and set(c)=={'type','tag'}:
            if not isinstance(c['tag'],str):
                raise ValueError(c)
        elif c.get('type') == 'neoforge:not' and set(c)=={'type','value'}:
            validate_gates([c['value']])
        else:
            raise ValueError(c)

def outputs(z, items, fluids):
    seen = Counter()
    files = {}
    pending = {}
    for path in sorted(z.namelist()):
        if not path.startswith(RECIPE_PREFIX) or not path.endswith('.json'):
            continue
        source=json.loads(z.read(path))
        kind=source['type']
        if kind not in TYPES:
            continue
        seen[kind]+=1
        n = len(source['ingredients'])
        if (kind in SINGLE and n != 1
                or kind in {"create:item_application", "create:deploying", "create:filling"} and n != 2
                or kind == 'create:pressing' and len(source['results']) != 1):
            raise ValueError(f'Unsupported shape: {path}')
        gates=source.get(CONDITIONS,[])
        validate_gates(gates)
        remote={c['modid'] for c in gates if c['type']=='neoforge:mod_loaded'}
        remote |= set().union(*(DEPENDENCIES.get(mod, set()) for mod in remote))
        result=dict(source)
        result['ingredients']=[item_ingredient(i) for i in source['ingredients']]
        result['results']=[dict(r,id=RENAMED_ITEMS.get(r['id'],r['id'])) for r in source['results']]
        missing=[]
        for r in result['results']:
            id=r['id']
            lookup=fluids if 'amount' in r else items
            if id not in lookup and id.split(':')[0] not in remote:
                if not ('amount' in r and id=='minecraft:milk' and 'create:milk' in fluids):
                    missing.append(id)
        for ing in result['ingredients']:
            if isinstance(ing,dict):
                assert kind in BASIN, path
                id=ing.get('fluid')
                if id is not None and id not in fluids and id.split(':')[0] not in remote: missing.append(id)
                continue
            for id in ing if isinstance(ing,list) else [ing]:
                if not id.startswith('#') and id not in items and id.split(':')[0] not in remote:
                    # The upstream Neapolitan drain input actually names the
                    # Farmers Delight bottle. Keep this typo and only let it
                    # match where that actual item also resolves.
                    if not (path == 'data/create/recipe/emptying/compat/neapolitan/milk_bottle.json'
                            and id == 'farmersdelight:milk_bottle'):
                        missing.append(id)
        if missing: pending[path]=sorted(set(missing))
        else: files[path]=json_out(result)
    if dict(seen)!=TYPES:
        raise ValueError(f'Wrong version or missing originals: {seen}')
    return files,pending

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--root',default=ROOT,type=Path)
    p.add_argument('--create',default=DEFAULT_CREATE,type=Path)
    p.add_argument('--horizon-data',default=DEFAULT_HORIZON,type=Path)
    p.add_argument('--neoforge',type=Path,default=next(iter(sorted(NEOFORGE_CACHES.glob('*/neoforge-21.1.228-universal.jar'))),None))
    p.add_argument('--content',action='append',default=[],type=Path)
    p.add_argument('--check',action='store_true')
    a=p.parse_args()
    if hashlib.sha256(a.create.read_bytes()).hexdigest()!=CREATE_SHA256:
        p.error('expected pinned original Create 6.0.10-280 jar')
    roots=[a.root,*a.content]
    items=set(json.loads((a.horizon_data/'items.json').read_bytes())) | set(declared_items(roots))
    fluids={"minecraft:water","minecraft:lava","minecraft:flowing_water","minecraft:flowing_lava"}
    for root in roots:
        for path in (root/'data').glob('*/horizon/fluid/**/*.json'):
            ns,_,_,*name=path.relative_to(root/'data').parts
            fluids.add(ns+':'+Path(*name).as_posix()[:-5])
    if not a.neoforge or hashlib.sha256(a.neoforge.read_bytes()).hexdigest()!=NEOFORGE_SHA256:
        p.error('expected pinned NeoForge common tags from 21.1.228')
    with ZipFile(a.create) as z: files,pending=outputs(z,items,fluids)
    print(json.dumps({'emitted':len(files),'pending':pending},indent=2))
    needed=set()
    for recipe in files.values():
        for ing in json.loads(recipe)['ingredients']:
            needed.update(id[1:] for id in (ing if isinstance(ing,list) else [ing])
                          if isinstance(id,str) and id.startswith(('#c:','#create:')))
    projectags={tag:d for tag,_,d in item_tags(a.root)}
    with ZipFile(a.neoforge) as z:
        tags={tag:(path,d) for tag,path,d in archive_tags(z,{'c'})}
    with ZipFile(a.create) as z:
        tags.update({tag:(path,d) for tag,path,d in archive_tags(z,{'create'})})
    seen=set()
    while needed:
        tag=min(needed); needed.remove(tag)
        if tag in seen or tag not in tags: continue
        seen.add(tag)
        path,src=tags[tag]
        existing=projectags.get(tag,{})
        combined=merge(src,existing)
        if combined!=existing:
            files[path]=json_out(combined)
        needed.update(ref[1:] for ref,required in identifiers(src['values'])
                      if required and ref.startswith(('#c:','#create:')))
    for name in pending:
        if (a.root/name).exists():
            p.error(f'previous output now has unresolved items: {name}')
    diffs=[]
    for name,data in files.items():
        dest=a.root/name
        if a.check:
            if not dest.is_file() or dest.read_bytes()!=data: diffs.append(name)
        else:
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(data)
    if diffs: p.error(f'missing or changed outputs: {diffs!r}')

if __name__ == '__main__': main()
