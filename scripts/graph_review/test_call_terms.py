import importlib.util
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3
import call_terms
from test_body_terms import binary, boolean, expr, function, integer, place


def call(key, arg):
    return expr("call", "i64", callee=key, args=[arg])


class CallTermsTests(unittest.TestCase):
    def test_substitution_contracts_and_repeated_calls(self):
        callee = function(binary("+", place("x"), integer(1)))
        callee["requires_graph"] = [binary(">", place("x"), integer(0), "bool")]
        callee["ensures_graph"] = [binary(">", place("r"), place("x"), "bool")]
        root = function(binary("+", call("f", place("x")), call("f", integer(2))))
        terms = call_terms.lower({"root": root, "f": callee}, "root")

        def at(term, n):
            return z3.simplify(
                z3.substitute(term, (terms.args[0], z3.BitVecVal(n, 64)))
            )

        self.assertTrue(z3.is_true(at(terms.body[1], 3)))
        self.assertEqual(at(terms.body[0], 3).as_signed_long(), 7)
        self.assertTrue(z3.is_false(at(terms.body[1], 0)))
        self.assertTrue(z3.is_false(at(terms.body[1], (1 << 63) - 1)))
        callee["ensures_graph"] = [boolean(False)]
        self.assertTrue(
            z3.is_false(
                z3.simplify(
                    call_terms.lower({"root": root, "f": callee}, "root").body[1]
                )
            )
        )

    def test_lazy_call_and_argument_safety(self):
        callee = function(place("x"))
        bad = call("f", binary("/", integer(1), integer(0)))
        body = expr(
            "if", "i64", condition=boolean(False), **{"then": bad, "else": integer(4)}
        )
        terms = call_terms.lower({"root": function(body), "f": callee}, "root")
        self.assertTrue(z3.is_true(z3.simplify(terms.body[1])))
        terms = call_terms.lower({"root": function(bad), "f": callee}, "root")
        self.assertTrue(z3.is_false(z3.simplify(terms.body[1])))

    def test_rejects_cycles_and_clause_limits(self):
        with self.assertRaises(ValueError):
            call_terms.lower({"f": function(call("f", place("x")))}, "f")
        node = function(integer(0))
        node["requires_graph"] = [boolean(True)] * 9
        with self.assertRaises(ValueError):
            call_terms.lower({"f": node}, "f")
