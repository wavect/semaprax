"""Decode a real v10 graph, then refuse individually corrupted projections."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from reify import reify  # noqa: E402

SOURCE = """module kernel;

@id("app.main")
fn main() -> i64
{
    let n = 7;
    rec(n, test(n, -5, false))
}

@id("app.test")
fn test(x: i64, y: i64, flag: bool) -> bool
    ensures result || rec(y, flag) != 0
{
    let z = x + y;
    let check = flag && z > 0;
    (check || !flag) && (flag != false)
}

@id("app.loop")
fn rec(x: i64, flag: bool) -> i64
    requires x > 0
    requires test(x, x, flag)
    ensures if flag { result < x } else { result != rec(1, true) }
{
    if flag { -x } else { rec(x - 1, test(1, x, true)) }
}
"""


@unittest.skipUnless(os.getenv("SPX"), "set SPX to the semaprax executable")
class Graph(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.graph = cls.project(SOURCE)

    @staticmethod
    def project(source):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "kernel.spx"
            path.write_text(source, encoding="utf-8")
            return json.loads(
                subprocess.check_output(
                    [os.environ["SPX"], "graph", str(path)], timeout=30
                )
            )

    def test_graph_order_and_recursive_calls(self):
        main, test, loop = reify(self.graph)
        self.assertEqual(
            main,
            {
                "id": "app.main",
                "params": [],
                "ret": "i64",
                "body": (
                    "letIn",
                    ("i", 7),
                    (
                        "call",
                        2,
                        [
                            ("var", 0),
                            ("call", 1, [("var", 0), ("neg", ("i", 5)), ("b", False)]),
                        ],
                    ),
                ),
                "requires": [],
                "ensures": [],
            },
        )
        self.assertEqual(
            test,
            {
                "id": "app.test",
                "params": ["i64", "i64", "bool"],
                "ret": "bool",
                "body": (
                    "letIn",
                    ("arith", "add", ("var", 0), ("var", 1)),
                    (
                        "letIn",
                        ("and", ("var", 3), ("cmp", "gt", ("var", 0), ("i", 0))),
                        (
                            "and",
                            ("or", ("var", 0), ("not", ("var", 4))),
                            ("cmp", "ne", ("var", 4), ("b", False)),
                        ),
                    ),
                ),
                "requires": [],
                "ensures": [
                    (
                        "or",
                        ("var", 0),
                        ("cmp", "ne", ("call", 2, [("var", 2), ("var", 3)]), ("i", 0)),
                    )
                ],
            },
        )
        self.assertEqual(
            loop["body"],
            (
                "ite",
                ("var", 1),
                ("neg", ("var", 0)),
                (
                    "call",
                    2,
                    [
                        ("arith", "sub", ("var", 0), ("i", 1)),
                        ("call", 1, [("i", 1), ("var", 0), ("b", True)]),
                    ],
                ),
            ),
        )

        self.assertEqual(
            loop["requires"],
            [
                ("cmp", "gt", ("var", 0), ("i", 0)),
                ("call", 1, [("var", 0), ("var", 0), ("var", 1)]),
            ],
        )
        # Index 0 is the result, and the parameters follow.
        self.assertEqual(
            loop["ensures"],
            [
                (
                    "ite",
                    ("var", 2),
                    ("cmp", "lt", ("var", 0), ("var", 1)),
                    ("cmp", "ne", ("var", 0), ("call", 2, [("i", 1), ("b", True)])),
                )
            ],
        )

    def test_entry_identity_is_free(self):
        renamed = reify(self.project(SOURCE.replace("app.main", "kernel.start")))
        self.assertEqual(renamed[0]["id"], "kernel.start")
        renamed[0]["id"] = "app.main"
        self.assertEqual(renamed, reify(self.graph))

    def test_function_without_an_identity(self):
        source = SOURCE.replace('@id("app.test")\n', "")
        plain = reify(self.project(source))
        self.assertEqual(plain[1]["id"], "auto:kernel.test")
        plain[1]["id"] = "app.test"
        self.assertEqual(plain, reify(self.graph))
        for wrong in ("auto:kernel.rec", "auto:other.test"):
            doc = json.loads(
                json.dumps(self.project(source)).replace("auto:kernel.test", wrong)
            )
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                reify(doc)

    def test_refusals(self):
        for case in (
            "schema",
            "permits",
            "extra declaration",
            "duplicate function",
            "unstable",
            "origin",
            "unknown origin",
            "derived identity",
            "effect",
            "entry identity",
            "entry name",
            "second main",
            "contract literal",
            "contract type",
            "contract path",
            "contract order",
            "contract call inventory",
            "early result",
            "foreign result",
            "wrong result",
            "wrong param",
            "duplicate parameter",
            "unknown callee",
            "arity",
            "call inventory",
            "wrong argument",
            "type facts",
            "duplicate expression",
            "wrong path",
            "wrong root",
            "projection",
            "self reference",
            "statement",
            "binding type",
            "ownership",
            "operand type",
            "bool ordering",
            "boolean literal",
            "overflow",
            "integer spelling",
            "unknown field",
            "unknown operator",
        ):
            with self.subTest(case=case):
                doc = copy.deepcopy(self.graph)
                main, test, loop = [n for n in doc["nodes"] if n["kind"] == "function"]
                entry = main["body"]["tail"]
                literal = main["body"]["statements"][0]["value"]
                first = test["body"]["statements"][0]
                left = first["value"]["left"]
                if case == "schema":
                    doc["schema"] = "semaprax.graph.v11"
                elif case == "permits":
                    doc["permits"] = ["fs"]
                elif case == "extra declaration":
                    doc["nodes"].append({"kind": "record", "id": "extra"})
                elif case == "duplicate function":
                    doc["nodes"].append(loop)
                elif case == "unstable":
                    loop["persistent"] = False
                elif case == "origin":
                    loop["identity_origin"] = "automatic"
                elif case == "unknown origin":
                    loop["identity_origin"] = "compiler_owned"
                elif case == "derived identity":
                    loop.update(identity_origin="automatic", persistent=False)
                elif case == "effect":
                    main["effects"] = ["io"]
                elif case == "entry identity":
                    doc["entrypoint"] = "app.other"
                elif case == "entry name":
                    main["name"] = "start"
                elif case == "second main":
                    doc["entrypoint"] = "app.test"
                elif case == "contract literal":
                    main["requires_graph"] = [True]
                elif case == "contract type":
                    loop["requires_graph"][0] = loop["requires_graph"][0]["left"]
                elif case == "contract path":
                    loop["ensures_graph"], loop["requires_graph"] = (
                        loop["requires_graph"],
                        loop["ensures_graph"],
                    )
                elif case == "contract order":
                    loop["requires_graph"].reverse()
                elif case == "contract call inventory":
                    test["ensures_graph"].pop()
                elif case == "early result":
                    loop["requires_graph"][0]["left"]["place"]["root"] = loop["result"][
                        "id"
                    ]
                elif case == "foreign result":
                    clause = test["ensures_graph"][0]["left"]
                    clause["place"]["root"] = loop["result"]["id"]
                elif case == "wrong result":
                    loop["result"]["type_id"] = "bool"
                elif case == "wrong param":
                    test["params"][0]["type_id"] = "bool"
                elif case == "duplicate parameter":
                    test["params"][0]["id"] = test["params"][1]["id"]
                elif case == "unknown callee":
                    entry["callee"] = "app.unknown"
                elif case == "arity":
                    entry["args"].pop()
                elif case == "call inventory":
                    main["calls"].reverse()
                elif case == "wrong argument":
                    entry["args"][1]["args"][2].update(
                        kind="int", type_id="i64", value="1"
                    )
                elif case == "type facts":
                    doc["type_facts"][0]["facts"]["needs_drop"] = True
                elif case == "duplicate expression":
                    left["id"] = first["value"]["right"]["id"]
                elif case == "wrong path":
                    left["id"] += ".unexpected"
                elif case == "wrong root":
                    left["place"]["root"] = loop["params"][0]["id"]
                elif case == "projection":
                    left["place"]["projections"] = ["field"]
                elif case == "self reference":
                    left["place"]["root"] = first["binding"]["id"]
                elif case == "statement":
                    first["kind"] = "assign"
                elif case == "binding type":
                    first["binding"]["type_id"] = "bool"
                elif case == "ownership":
                    left["ownership_mode"] = "borrow"
                elif case == "operand type":
                    left["type_id"] = "bool"
                elif case == "bool ordering":
                    test["body"]["tail"]["right"]["op"] = "<"
                elif case == "boolean literal":
                    entry["args"][1]["args"][2]["value"] = 0
                elif case == "overflow":
                    literal["value"] = str(1 << 63)
                elif case == "integer spelling":
                    literal["value"] = "07"
                elif case == "unknown field":
                    literal["effects"] = ["io"]
                elif case == "unknown operator":
                    first["value"]["op"] = "**"
                with self.assertRaises(ValueError):
                    reify(doc)


if __name__ == "__main__":
    unittest.main()
