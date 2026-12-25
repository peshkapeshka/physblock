#!/usr/bin/env python3
"""Resolve generated building blocks against the Horizon export and Create JAR (read only).
Usage: python3 tools/check_decor_resources.py --cache PATH_TO_MOD_CONTENT_HASH
Does not launch the game or copy any models/textures.
"""
import argparse
import json
from pathlib import Path
from zipfile import ZipFile
from gen_decor import blocks, DEFAULT_JAR, ROOT, outputs


def read(path):
    return json.loads(path.read_text())


def models(value):
    if isinstance(value, list):
        for child in value:
            yield from models(child)
    elif isinstance(value, dict):
        for key,v in value.items():
            if key=='model':
                yield v
            else:
                yield from models(v)


def cases(condition):
    if isinstance(condition,list):
        for term in condition:
            yield from cases(term)
    elif isinstance(condition,dict):
        for key, value in condition.items():
            if key in ('OR','AND'):
                yield from cases(value)
            else:
                yield key,str(value).split('|')


def validate(cache, jar):
    state_data=read(cache/'model-states.json')
    seen=set()
    declarations=dict(blocks())
    with ZipFile(jar) as z:
        files=set(z.namelist())
        def resolve(name):
            if name in seen:
                return
            seen.add(name)
            ns,_,path=name.partition(':')
            if not path:
                ns,path='minecraft',ns
            if ns=='minecraft' and path in ('builtin/generated','builtin/entity'):
                return
            f=f'assets/{ns}/models/{path}.json'
            if (ROOT/f).exists():
                j=read(ROOT/f)
            elif f in files:
                j=json.loads(z.read(f))
            else:
                assert (cache/f).exists(),f
                j=read(cache/f)
            if 'parent' in j:
                resolve(j['parent'])

        for path,expected in outputs(z):
            assert read(ROOT/path)==expected,path
        total_states=0
        for n,decl in declarations.items():
            schema=state_data[decl['template']]['schema']
            allowed={k:{str(v) for v in vs['named']} for k,vs in schema.items()}
            for k,prop in decl.get('state_properties',{}).items():
                assert k not in allowed,(n,k)
                allowed[k]=set(prop.get('values',['true','false']))
            checks=[]
            for k,v in decl.get('default_state',{}).items():
                checks.append((k,[v]))
            bs=json.loads(z.read(f'assets/create/blockstates/{n}.json'))
            for ck in bs.get('variants',{}):
                for field in filter(None,ck.split(',')):
                    k,v=field.split('=')
                    checks.append((k,[v]))
            for part in bs.get('multipart',[]):
                checks.extend(cases(part.get('when',{})))
            for k,vs in checks:
                assert k in allowed and set(vs)<=allowed[k],(n,k,vs,allowed.get(k))
            count=1
            for vs in allowed.values():
                count*=len(vs)
            total_states+=count
            for m in models(bs):
                resolve(m)
            resolve('create:item/'+n)
        print(f'{len(declarations)} blocks, {total_states} generated block states, '
              f'{len(seen)} model references resolved, no visual assets copied.')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--jar',type=Path,default=DEFAULT_JAR)
    p.add_argument('--cache',type=Path,required=True)
    a=p.parse_args()
    validate(a.cache,a.jar)
