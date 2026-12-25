#!/usr/bin/env python3
"""Check that lowering never publishes geometry without its original semantics."""
import copy
import unittest

from lower_ponder import Project, blocked
from test_ponder_source import call, expr, id_, integer, local, node, timeline


def string(s):
    return node("STRING_LITERAL",value=s)


def direction(s):
    return node("MEMBER_SELECT",recv=id_("Direction"),member=s)


def scene(method,*args):
    return expr(call(id_("scene"),method,*args))


def facade(receiver,method,*args):
    return expr(call(call(id_("scene"),receiver),method,*args))


def util(receiver,method,*args):
    return call(call(id_("util"),receiver),method,*args)


def synthetic(steps):
    m=timeline(*steps)
    m["parameters"].append(local("util","SceneBuildingUtil",None))
    return m


ACTOR=util("grid","at",integer(2),integer(1),integer(3))
SELECTION=util("select","position",ACTOR)
OPEN=[
    scene("title",string("test_deployer"),string("Test")),
    scene("configureBasePlate",integer(0),integer(0),integer(5)),
    facade("world","showSection",SELECTION,direction("DOWN")),
]
GEO={
    "size":[5,2,5],
    "blocks":[{"pos":[2,1,3],"state":0,"nbt":{
        "Speed":32.0,"Mode":"USE","State":"WAITING","Timer":0,"Filter":{"id":"minecraft:air"}
    }}],
    "palette":[{"Name":"create:deployer"}],
}
EN={"create.ponder.test_deployer.header":"Test"}
COMPLETE=OPEN+[
    facade("world","moveDeployer",ACTOR,integer(1),integer(30)),
    scene("idle",integer(31)),
    facade("world","moveDeployer",ACTOR,integer(-1),integer(30)),
    scene("idle",integer(30)),
]


class LoweringTests(unittest.TestCase):
    def test_render_requires_a_supported_animated_template_object(self):
        name,last,actions=Project(synthetic(COMPLETE),GEO,EN).compile()
        self.assertEqual((name,last),("test_deployer",61))
        self.assertEqual(actions[0],(0,"Spin",actions[1][2],32.0))
        self.assertEqual([(a[0],a[3],a[4]) for a in actions if a[1]=="DeployerMove"],
                         [(0,1.0,30),(31,-1.0,30)])
        invalid=copy.deepcopy(GEO)
        invalid["blocks"][0]["nbt"]["HeldItem"]={"id":"minecraft:diamond","count":1}
        p=Project(synthetic(COMPLETE),invalid,EN)
        with self.assertRaisesRegex(ValueError,"unsupported Deployer preview fields"):
            p.compile()
        self.assertEqual(p.ops,[])

    def test_unknown_world_call_rejects_entire_prefix(self):
        entry=facade("world","showIndependentSection",SELECTION,direction("DOWN"))
        m=synthetic(COMPLETE+[entry])
        p=Project(m,GEO,EN)
        with self.assertRaisesRegex(ValueError,r"line 7, tick 61: world.showIndependentSection: no implemented"):
            p.compile()
        self.assertEqual(p.ops,[])
        self.assertEqual(blocked(m)["unsupported"][-1]["requires"],"shared_depth")

    def test_overlap_and_wrong_actor_are_not_lowered_as_valid_motion(self):
        m=synthetic(OPEN+[
            facade("world","moveDeployer",ACTOR,integer(1),integer(30)),
            scene("idle",integer(4)),
            facade("world","moveDeployer",ACTOR,integer(-1),integer(30)),
        ])
        with self.assertRaisesRegex(ValueError,"overlap or arm range"):
            Project(m,GEO,EN).compile()
        geo=copy.deepcopy(GEO)
        geo["palette"][0]["Name"]="create:shaft"
        with self.assertRaisesRegex(ValueError,"missing rendered Deployer target"):
            Project(synthetic(COMPLETE),geo,EN).compile()

    def test_not_a_general_java_execution_engine(self):
        helper=node("METHOD_INVOCATION",callee=id_("danger"),args=[])
        p=Project(synthetic(OPEN+[expr(helper)]+COMPLETE),GEO,EN)
        with self.assertRaisesRegex(ValueError,"unresolved binding or side effect"):
            p.compile()
        self.assertEqual(p.ops,[])
        p=Project(synthetic(OPEN+[node("IF",cond=id_("unknown"),then=expr(helper),**{"else":None})]),GEO,EN)
        with self.assertRaisesRegex(ValueError,"unsupported lowering statement IF"):
            p.compile()
        self.assertEqual(p.ops,[])

    def test_untranslated_source_does_not_emit_unverified_overlay(self):
        overlay=call(call(id_("scene"),"overlay"),"showText",integer(10))
        overlay=call(overlay,"pointAt",util("vector","topOf",ACTOR))
        overlay=call(overlay,"placeNearTarget")
        overlay=call(overlay,"text",string("unverified localized string"))
        p=Project(synthetic(COMPLETE+[expr(overlay)]),GEO,EN)
        with self.assertRaisesRegex(ValueError,"original localized caption differs"):
            p.compile()
        self.assertEqual(p.ops,[])


if __name__=="__main__":
    unittest.main()
