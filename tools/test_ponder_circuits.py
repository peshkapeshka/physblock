#!/usr/bin/env python3
"""Negative corpus for exact isolated latch scene lowering."""
import copy
import unittest

from lower_ponder_circuits import Circuit
from test_ponder_source import call,expr,id_,integer,local,node,timeline


def scene(method,*args):
    return expr(call(id_("scene"),method,*args))


def world(method,*args):
    return expr(call(call(id_("scene"),"world"),method,*args))


def util(receiver,method,*args):
    return call(call(id_("util"),receiver),method,*args)


LATCH="create:powered_latch"
TEMPLATE={
    "size":[5,2,5],
    "blocks":[{"pos":[2,1,2],"state":0},{"pos":[0,1,2],"state":1}],
    "palette":[{"Name":LATCH,"Properties":{"powered":"false","powering":"false","facing":"east"}},
               {"Name":"minecraft:redstone_lamp","Properties":{"lit":"false"}}],
}
POS=util("grid","at",integer(2),integer(1),integer(2))
AREA=util("select","fromTo",*(integer(i) for i in [2,1,2,0,1,2]))
POWER=node("MEMBER_SELECT",recv=id_("PoweredLatchBlock"),member="POWERING")


def project(*steps,template=None,subject=LATCH):
    tree=timeline(*steps)
    tree["parameters"].append(local("util","SceneBuildingUtil",None))
    return Circuit(tree, template or TEMPLATE, {}, subject)


class CircuitTests(unittest.TestCase):
    def test_actual_toggle_updates_only_supported_state_properties(self):
        s=project(world("toggleRedstonePower",AREA),world("cycleBlockProperty",POS,POWER)).run()
        self.assertIsNone(s.block)
        self.assertEqual(s.ops,[
            (0,"Set",(0,1,2),"minecraft:redstone_lamp[lit=true]"),
            (0,"Set",(2,1,2),"create:powered_latch[facing=east,powered=true,powering=false]"),
            (0,"Set",(2,1,2),"create:powered_latch[facing=east,powered=true,powering=true]"),
        ])

    def test_forbid_arbitrary_scene_properties_and_drop_the_genuine_prefix(self):
        unknown=node("MEMBER_SELECT",recv=id_("PoweredLatchBlock"),member="POWERED_SIDE")
        p=project(world("toggleRedstonePower",AREA),world("cycleBlockProperty",POS,unknown))
        with self.assertRaisesRegex(ValueError,"only the original latch output"):
            p.compile()
        self.assertEqual(p.ops,[])

    def test_forbid_render_only_fake_movement_and_added_be_data(self):
        p=project(world("toggleRedstonePower",AREA),world("moveSection",id_("elsewhere")))
        with self.assertRaisesRegex(ValueError,"unimplemented circuit instruction"):
            p.compile()
        self.assertEqual(p.ops,[])
        geo=copy.deepcopy(TEMPLATE)
        geo["blocks"][0]["nbt"]={"untrusted":1}
        with self.assertRaisesRegex(ValueError,"unknown circuit cells"):
            project(template=geo)
        with self.assertRaisesRegex(ValueError,"exactly its original latch"):
            project(subject="create:powered_toggle_latch")


if __name__=="__main__":
    unittest.main()
