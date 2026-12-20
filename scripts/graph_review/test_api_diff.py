import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import api_diff


def node(identity, name=None, *, calls=(), requires=(), ensures=(), effects=()):
    return {
        "id": identity,
        "name": name or identity,
        "kind": "function",
        "persistent": True,
        "params": [
            {"id": "p", "name": "x", "type_id": "i64", "ownership_mode": "value"}
        ],
        "result": {"id": "r", "type_id": "i64", "ownership_mode": "value"},
        "return_type_id": "i64",
        "requires_graph": list(requires),
        "ensures_graph": list(ensures),
        "effects": list(effects),
        "calls": list(calls),
        "body": {"kind": "int", "value": "1"},
    }


def fake_checked(nodes, other="unchanged"):
    snapshot = {
        "source": "s",
        "graph": "g",
        "revision": "r",
        "functions": {key: {"calls": row["calls"]} for key, row in nodes.items()},
    }
    return snapshot, nodes, other


def compare(old, new, ids, roots, old_other="same", new_other="same"):
    with patch.object(
        api_diff.impact,
        "checked",
        side_effect=[fake_checked(old, old_other), fake_checked(new, new_other)],
    ):
        raw = api_diff.compare(
            b"old",
            b"old source",
            b"new",
            b"new source",
            "compiler",
            json.dumps(ids).encode(),
            json.dumps(roots).encode(),
        )
    return json.loads(raw)


class ApiDiffTests(unittest.TestCase):
    def test_signature_effect_contract_and_added_separate(self):
        old = {"f": node("f", requires=[{"id": "c1", "kind": "bool", "value": True}])}
        new = copy.deepcopy(old)
        new["f"]["params"][0]["ownership_mode"] = "borrow"
        new["f"]["effects"] = ["clock.read"]
        new["f"]["requires_graph"] = [{"id": "c1", "kind": "bool", "value": False}]
        new["g"] = node("g", ensures=[{"id": "c2", "kind": "bool", "value": True}])
        result = compare(old, new, ["g", "f"], ["f"])
        first, second = result["changes"]
        self.assertEqual((first["id"], first["kind"]), ("f", "changed"))
        self.assertTrue(first["signature_changed"])
        self.assertEqual(first["effects_added"], ["clock.read"])
        self.assertEqual(first["clauses"]["requires"]["changes"][0]["kind"], "changed")
        self.assertEqual((second["id"], second["kind"]), ("g", "added"))
        self.assertEqual(second["clauses"]["ensures"]["changes"][0]["kind"], "added")
        self.assertEqual(first["clauses"]["requires"]["before_count"], 1)

    def test_body_only_does_not_seed_and_clause_order_is_observed(self):
        old = {"f": node("f", requires=[{"id": "a"}, {"id": "b"}])}
        new = copy.deepcopy(old)
        new["f"]["body"] = {"kind": "int", "value": "2"}
        self.assertEqual(compare(old, new, ["f"], ["f"])["changes"], [])
        new["f"]["requires_graph"].reverse()
        changed = compare(old, new, ["f"], ["f"])["changes"][0]
        self.assertEqual(
            [x["index"] for x in changed["clauses"]["requires"]["changes"]], [0, 1]
        )

    def test_consumers_follow_both_graphs_cycles_and_removed_edges(self):
        old = {
            "f": node("f"),
            "bridge": node("bridge", calls=["f", "root"]),
            "root": node("root", calls=["bridge"]),
            "other": node("other"),
        }
        new = copy.deepcopy(old)
        new["bridge"]["calls"] = ["root"]
        new["f"]["name"] = "renamed"
        report = compare(old, new, ["f"], ["root", "other"])
        rows = {r["id"]: r for r in report["roots"]}
        self.assertTrue(rows["root"]["selected"])
        self.assertEqual(rows["root"]["before"]["distance"], 2)
        self.assertIsNone(rows["root"]["after"])
        self.assertFalse(rows["other"]["selected"])
        uncertain = compare(old, new, ["f"], ["other"], "x", "y")
        self.assertTrue(uncertain["noncall_change"])
        self.assertTrue(uncertain["roots"][0]["selected"])

    def test_removed_function_and_unknown_inventories(self):
        old = {"f": node("f"), "root": node("root", calls=["f"])}
        new = {"root": node("root")}
        report = compare(old, new, ["f"], ["f", "root"])
        self.assertEqual(report["changes"][0]["kind"], "removed")
        self.assertFalse(report["roots"][0]["after_present"])
        with self.assertRaises(ValueError):
            compare(old, new, ["missing"], [])
        with self.assertRaises(ValueError):
            compare(old, new, ["f", "f"], [])
        with self.assertRaises(ValueError):
            api_diff.signature(
                dict(node("bad"), result={"type_id": "bool", "ownership_mode": "value"})
            )

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler not configured")
    def test_live_cli_changed_contract_and_removed_call(self):
        compiler = Path(os.environ["SPX"])
        self.assertTrue(compiler.is_absolute())
        old = """module probe;
@id("probe.f") fn f(x: i64) -> i64 requires x >= 0 ensures result >= 0 { x }
@id("app.main") fn main() -> i64 { f(2) }
"""
        new = """module probe;
@id("probe.f") fn renamed(y: i64) -> i64 requires y > 0 ensures result >= 0 { y }
@id("app.main") fn main() -> i64 { 2 }
"""
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            before, after, ids, roots, receipt = [
                work / name
                for name in (
                    "old.spx",
                    "new.spx",
                    "ids.json",
                    "roots.json",
                    "receipt.json",
                )
            ]
            before.write_text(old)
            after.write_text(new)
            ids.write_text('["probe.f"]')
            roots.write_text('["app.main"]')
            script = Path(api_diff.__file__).resolve()
            cmd = [
                sys_executable(),
                "-I",
                "-B",
                str(script),
                "--compiler",
                str(compiler),
                "--before",
                str(before),
                "--after",
                str(after),
                "--ids",
                str(ids),
                "--roots",
                str(roots),
            ]
            first = subprocess.run(cmd, capture_output=True, timeout=60, check=True)
            report = json.loads(first.stdout)
            self.assertEqual(report["changes"][0]["id"], "probe.f")
            self.assertTrue(report["changes"][0]["signature_changed"])
            self.assertTrue(report["roots"][0]["selected"])
            self.assertIsNotNone(report["roots"][0]["before"])
            self.assertIsNone(report["roots"][0]["after"])
            receipt.write_bytes(first.stdout)
            replay = subprocess.run(
                cmd + ["--verify", str(receipt)],
                capture_output=True,
                timeout=60,
                check=True,
            )
            self.assertEqual(first.stdout, replay.stdout)
            receipt.write_bytes(b"{}\n")
            stale = subprocess.run(
                cmd + ["--verify", str(receipt)], capture_output=True, timeout=60
            )
            self.assertEqual(stale.returncode, 1)
            self.assertEqual(stale.stdout, b"")


def sys_executable():
    import sys

    return sys.executable


if __name__ == "__main__":
    unittest.main()
