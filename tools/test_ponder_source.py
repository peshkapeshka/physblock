#!/usr/bin/env python3
"""Independent guards for read-only Ponder source traces."""
import gzip
import struct
import unittest

from trace_ponder_source import Env, Schedule, scalar, static_operations, template_metrics


def node(kind, **fields):
    return {"kind":kind,"line":7,**fields}


def id_(name):
    return node("IDENTIFIER",name=name)


def integer(value):
    return node("INT_LITERAL",value=value)


def call(receiver, member, *args):
    return node("METHOD_INVOCATION",callee=node("MEMBER_SELECT",recv=receiver,member=member),args=list(args))


def expr(e):
    return node("EXPRESSION_STATEMENT",expr=e)


def scope(*body):
    return node("BLOCK",body=list(body))


def bin_(kind,left,right):
    return node(kind,left=left,right=right)


def local(name, typ, init):
    return node("VARIABLE",name=name,type=typ,init=init)


def timeline(*steps):
    return {"parameters":[local("scene","SceneBuilder",None)],"body":scope(*steps)}


class SourceTraceTest(unittest.TestCase):
    def test_countdown_and_source_order_are_not_guessed(self):
        i=id_("i")
        scheduled=timeline(node("FOR_LOOP",
            init=[local("i","int",integer(3))],
            cond=bin_("GREATER_THAN",i,integer(0)),
            update=[expr(node("POSTFIX_DECREMENT",expr=i))],
            body=scope(
                expr(call(id_("scene"),"idle",i)),
                node("IF",cond=bin_("EQUAL_TO",i,integer(2)),
                     then=expr(call(id_("scene"),"rotateCameraY",integer(12))),**{"else":None}),
                expr(call(call(id_("scene"),"world"),"showSection",i)),
            ),
        ))
        s=Schedule(scheduled).run()
        self.assertIsNone(s.block)
        self.assertEqual(6,s.clock)
        self.assertEqual([(3,"world.showSection"),(5,"rotateCameraY"),(5,"world.showSection"),(6,"world.showSection")],
                         [(e["tick"],e["op"]) for e in s.events])
        self.assertEqual([2],s.events[2]["chain"][-1]["constants"])

    def test_unknown_branch_must_not_emit_later_ticks(self):
        method=timeline(expr(call(id_("scene"),"idle",integer(10))),
            node("IF",cond=id_("unknown"),then=expr(call(id_("scene"),"idle",integer(100))),**{"else":None}),
            expr(call(id_("scene"),"rotateCameraY",integer(2))))
        s=Schedule(method).run()
        self.assertEqual((10,[]),(s.clock,s.events))
        self.assertIn("unresolved branch",s.block)
        self.assertEqual(["rotateCameraY"],static_operations(method["body"],{"scene"}))

    def test_scene_helper_inside_bound_expression_is_not_zero_time(self):
        s=Schedule(timeline(
            local("x","int",call(id_("Helper"),"build",id_("scene"))),
            expr(call(id_("scene"),"idle",integer(2))),
        )).run()
        self.assertIn("unresolved scene helper",s.block)
        self.assertEqual(0,s.clock)

    def test_lambda_is_preserved_without_calling_or_advancing_it(self):
        callback=node("LAMBDA_EXPRESSION",params=[],
                      body=scope(expr(call(id_("scene"),"idle",integer(500)))))
        s=Schedule(timeline(
            expr(call(call(id_("scene"),"world"),"modifyBlockEntity", callback)),
            expr(call(id_("scene"),"idle",integer(2))),
        )).run()
        self.assertIsNone(s.block)
        self.assertEqual(2,s.clock)
        self.assertEqual(callback,s.events[0]["chain"][1]["arguments"][0])
        self.assertEqual("isolated_mechanical_data",s.events[0]["category"])

    def test_java_integer_truncation_remainder_and_overflow(self):
        self.assertEqual(-2,scalar(bin_("DIVIDE",integer(-5),integer(2)),Env()))
        self.assertEqual(-1,scalar(bin_("REMAINDER",integer(-5),integer(2)),Env()))
        self.assertEqual(-2**31,scalar(bin_("PLUS",integer(2**31-1),integer(1)),Env()))

    def test_nbt_metrics_only_and_trailing_bytes_refused(self):
        def name(s): return struct.pack(">H",len(s))+s
        def i(x): return struct.pack(">i",x)
        def lst(key, item, n): return b"\x09"+name(key)+bytes([item])+i(n)
        base=b"\x0a\x00\x00"+lst(b"size",3,3)+i(1)+i(2)+i(3)
        base+=lst(b"blocks",10,1)+b"\x0a"+name(b"nbt")+b"\x00\x00"
        base+=lst(b"palette",10,1)+b"\x00"
        base+=lst(b"entities",10,0)+b"\x00"
        result=template_metrics(gzip.compress(base))
        self.assertEqual((1,1,0,True),(result["cells"],result["cells_with_nbt"],
                                     result["entities"],result["fits_611d1b0_geometry_budget"]))
        with self.assertRaisesRegex(ValueError,"trailing"):
            template_metrics(gzip.compress(base+b"!"))
        with self.assertRaisesRegex(ValueError,"truncated"):
            template_metrics(gzip.compress(base[:-1]))


if __name__=="__main__": unittest.main()
