#!/usr/bin/env python3
"""Install the three in-scope Create 6.0.10-280 mechanical recipes, retaining IDs."""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile
from gen_create_recipes import ROOT, DEFAULT_CREATE, CREATE_SHA256, ingredient, json_out

PREFIX = 'data/create/recipe/mechanical_crafting/'
ENABLED = {'crushing_wheel','potato_cannon','extendo_grip'}
EXCLUDED = {'wand_of_symmetry'}  # user's explicit exclusion; no invalid output is installed


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--root',type=Path,default=ROOT)
    p.add_argument('--create',type=Path,default=DEFAULT_CREATE)
    p.add_argument('--check',action='store_true')
    a=p.parse_args()
    if hashlib.sha256(a.create.read_bytes()).hexdigest()!=CREATE_SHA256:
        p.error('expected pinned Create 6.0.10-280 jar')
    with ZipFile(a.create) as z:
        names={n.removeprefix(PREFIX).removesuffix('.json') for n in z.namelist()
               if n.startswith(PREFIX) and n.endswith('.json')}
        if names!=ENABLED | EXCLUDED: p.error(f'unexpected original fixtures: {names}')
        for n in sorted(ENABLED):
            name=PREFIX+n+'.json'
            r=json.loads(z.read(name))
            assert r['type']=='create:mechanical_crafting' and type(r['accept_mirrored']) is bool
            assert r['result']['id']==f'create:{n}'
            r['key']={k:ingredient(v) for k,v in r['key'].items()}
            dst=a.root/name
            data=json_out(r)
            if a.check:
                if not dst.is_file() or dst.read_bytes()!=data:p.error(f'out of date: {name}')
            else:
                dst.parent.mkdir(parents=True,exist_ok=True)
                dst.write_bytes(data)
    print('3 original recipes; wand_of_symmetry excluded by request')

if __name__=='__main__':main()
