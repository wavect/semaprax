import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from divisors import review_divisors


def expr(identity, kind, **fields):
    return dict(id=identity, kind=kind, type_id="i64", ownership_mode="value", **fields)


def sample():
    left = expr("left", "int", value="4")
    right = expr("right", "place", place={"root": "p", "projections": []})
    body = expr("body", "binary", op="/", left=left, right=right)
    return {
        "id": "f",
        "kind": "function",
        "params": [{"id": "p", "type_id": "i64", "ownership_mode": "value"}],
        "requires_graph": [],
        "body": body,
    }


class DivisorTests(unittest.TestCase):
    def test_direct_and_refusals(self):
        original = sample()
        self.assertEqual(
            review_divisors(original), [{"id": "body", "parameter": "p", "op": "/"}]
        )
        for mutate in (
            lambda n: n.update(requires_graph=[{"id": "guard"}]),
            lambda n: n["body"]["right"]["place"].update(projections=["field"]),
            lambda n: n["body"]["right"]["place"].update(root="another"),
            lambda n: n["params"][0].update(type_id="u8"),
            lambda n: n["body"].update(type_id="u8"),
            lambda n: n["body"].update(op="+"),
        ):
            node = copy.deepcopy(original)
            mutate(node)
            self.assertEqual(review_divisors(node), [])

    def test_opaque_metadata_and_malformed(self):
        node = sample()
        node["body"] = expr("opaque", "unrecognized", arbitrary=node["body"])
        self.assertEqual(review_divisors(node), [])
        for invalid in (
            None,
            {},
            {"id": "f", "kind": "function"},
            dict(sample(), body=None),
            dict(sample(), params=[{"id": "p"}, {"id": "p"}]),
        ):
            with self.assertRaises(ValueError):
                review_divisors(invalid)

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler not configured")
    def test_checked_graph_branches_and_contract_boundary(self):
        exe = Path(os.environ["SPX"])
        self.assertTrue(exe.is_absolute())
        source = (
            "module fixture;\n"
            '@id("fixture.f") fn f(a:i64,b:i64)->i64 { if a > 0 { a / b } else { a % b } }\n'
            '@id("fixture.g") fn g(a:i64,b:i64)->i64 requires b != 0 { a / b }\n'
            '@id("app.main") fn main()->i64 { f(8,2) }\n'
        )
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "fixture.spx"
            path.write_text(source)
            output = subprocess.run(
                [str(exe), "graph", str(path)],
                capture_output=True,
                check=True,
                timeout=30,
            )
            graph = json.loads(output.stdout)
            funcs = {
                node["id"]: node
                for node in graph["nodes"]
                if node.get("kind") == "function"
            }
            found = review_divisors(funcs["fixture.f"])
            self.assertEqual([row["op"] for row in found], ["/", "%"])
            self.assertTrue(
                all(
                    row["parameter"] == funcs["fixture.f"]["params"][1]["id"]
                    for row in found
                )
            )
            self.assertEqual(review_divisors(funcs["fixture.g"]), [])
            self.assertEqual(review_divisors(funcs["app.main"]), [])
            self.assertEqual(path.read_text(), source)


if __name__ == "__main__":
    unittest.main()
