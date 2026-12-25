#!/usr/bin/env python3
"""Create 6.0.10 MIT: AllBlocks, AllItems, AllShapes, SchematicTableMenu and SchematicannonMenu."""
import json
import sys
from pathlib import Path
root=Path(__file__).resolve().parents[1]
def outputs():
 for n in ("schematic_table","schematicannon"):
  c=n=="schematicannon"
  shape=[[1,0,1,15,8,15],[0.5,8,0.5,15.5,11,15.5]] if c else [[4,0,4,12,12,12],[0,11,2,16,14,14]]
  def units(shape):return [[v/16 for v in a] for a in shape]
  d={"template":"minecraft:glass","properties":{"hardness":3.5 if c else 2.5,"explosion_resistance":3.5 if c else 2.5,"map_color":21 if c else 34,"occludes":False,"requires_tool":c,"sounds":"minecraft:dispenser" if c else "minecraft:lectern"}}
  if c:d["shapes"]={"default":units(shape)}
  else:
   fac=["north","south","east","west"]
   d.update(state_properties={"facing":{"type":"enum","values":fac}},default_state={"facing":"north"})
   d["shapes"]={"properties":["facing"],"values":{f:units(shape if f in fac[:2] else [[a[2],a[1],a[0],a[5],a[4],a[3]] for a in shape]) for f in fac}}
   d["collision_shapes"]={"default":units([[4,0,4,12,2,12],[5,2,5,11,14,11]])}
  yield f"data/create/horizon/block/{n}.json",d
  yield f"data/create/horizon/menu/{n}.json",{"slots":37 if c else 2,"results":[1,3] if c else [1]}
  yield f"data/create/loot_table/blocks/{n}.json",{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"create:"+n}],"conditions":[{"type":"minecraft:survives_explosion"}]}]}
 for n in ("schematic","empty_schematic","schematic_and_quill"):
  yield f"data/create/horizon/item/{n}.json",{"template":"minecraft:paper","max_stack_size":1}
 for n in ("schematic","empty_schematic","schematic_and_quill","schematic_table","schematicannon"):
  yield f"assets/create/items/{n}.json",{"model":{"type":"minecraft:model","model":"create:item/"+n}}
 for t,add in [("axe",["schematic_table"]),("pickaxe",["schematic_table","schematicannon"])]:
  p=f"data/minecraft/tags/block/mineable/{t}.json";d=json.loads((root/p).read_text())
  for v in add:
   if "create:"+v not in d["values"]:d["values"].append("create:"+v)
  yield p,d
 p="data/physblock/horizon/creative_tab/kinetics.json";d=json.loads((root/p).read_text())
 ids=["create:"+s for s in ("empty_schematic","schematic_and_quill","schematic","schematic_table","schematicannon")]
 d["items"]=[x for x in d["items"] if x not in ids]
 at=d["items"].index("create:clipboard")+1;d["items"][at:at]=ids
 yield p,d
bad=[]
for p,d in outputs():
 f=root/p
 if "--check" in sys.argv:
  if not f.is_file() or json.loads(f.read_text())!=d:bad.append(p)
 else:
  f.parent.mkdir(parents=True,exist_ok=True);f.write_text(json.dumps(d,indent=2)+'\n')
if bad:raise SystemExit(str(bad))
