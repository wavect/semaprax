import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import effects


CLEAN = {
    "kind": "cleanup_plan",
    "slots": [],
    "entry_state": {"live_owned_parameters": []},
    "exits": [{"finalize_in_order": []}],
}


def expr(ident, kind, **kwargs):
    return {
        "id": ident,
        "kind": kind,
        "type_id": "i64",
        "ownership_mode": "value",
        **kwargs,
    }


def fn(ident, body, declared=("process.stdout.write",), requires=(), ensures=()):
    return {
        "kind": "function",
        "id": ident,
        "persistent": True,
        "effects": list(declared),
        "requires_graph": list(requires),
        "ensures_graph": list(ensures),
        "body": body,
        "cleanup": CLEAN,
    }


def graph(*nodes):
    return effects.review.encode(
        {
            "schema": "semaprax.graph.v18",
            "view": {"kind": "module"},
            "revision": "sha256:" + "a" * 64,
            "nodes": list(nodes),
        }
    )


def op(ident, operation="core.host.stdout-write"):
    return expr(ident, "call", callee=operation, args=[])


def block(ident, *values):
    return expr(
        ident,
        "block",
        statements=[{"kind": "let", "value": value} for value in values],
        tail=expr(ident + "-tail", "int", value="0"),
    )


def call(ident, target):
    return expr(ident, "call", callee=target, args=[])


def report(*nodes):
    return effects.build(graph(*nodes), b"source", "sha256:compiler", "root")


class Model(unittest.TestCase):
    def test_multiple_calls_and_branch_max_not_dedup(self):
        leaf = fn("leaf", block("leaf-body", op("emit")))
        branch = expr(
            "if",
            "if",
            condition=expr("condition", "bool", value=True),
            then=block("then", call("one", "leaf"), call("two", "leaf")),
            **{"else": block("else", call("three", "leaf"))},
        )
        root = fn("root", branch)
        result = report(root, leaf)
        self.assertEqual(result["bound"]["effects"], {"process.stdout.write": 2})
        self.assertEqual(
            result["bound"]["normal_return_lower"], {"process.stdout.write": 1}
        )
        for limit, expected in [
            (1, "meets_static_minimum"),
            (2, "inconclusive"),
            (3, "impossible_static_minimum"),
        ]:
            self.assertEqual(
                effects.minimum_decision(result, {"process.stdout.write": limit})[0][
                    "status"
                ],
                expected,
            )
        self.assertEqual(len(result["sites"]), 1)
        self.assertEqual(result["sites"][0]["path"], ["root", "leaf"])
        self.assertEqual(
            effects.decision(result, {"process.stdout.write": 2})[0]["status"],
            "within_static_limit",
        )
        self.assertEqual(
            effects.decision(result, {"process.stdout.write": 1})[0]["status"],
            "above_static_limit",
        )
        self.assertEqual(
            effects.decision(result, {"network.write": 0})[0]["status"], "unknown"
        )

    def test_unsupported_loop_recursion_owned_and_unknown_ops_are_unknown(self):
        loop = expr(
            "loopblock",
            "block",
            statements=[
                {
                    "kind": "while",
                    "condition": expr("c", "bool", value=True),
                    "body": block("body", op("site")),
                }
            ],
            tail=expr("tail", "int", value="0"),
        )
        for node in (
            fn("root", loop),
            fn("root", call("self", "root")),
            fn("root", op("unknown", "core.host.unknown")),
            fn("root", expr("owned", "int", value="1", ownership_mode="own")),
            {**fn("root", op("cleanup")), "cleanup": {**CLEAN, "slots": [{}]}},
        ):
            value = report(node)
            self.assertEqual(value["bound"]["status"], "unknown")
            self.assertEqual(
                effects.decision(value, {"process.stdout.write": 99})[0]["status"],
                "unknown",
            )

    def test_arguments_and_contracts_count_once_and_unused_declarations_do_not(self):
        outer = expr(
            "outer", "call", callee="core.host.stdout-write", args=[op("inner")]
        )
        root = fn("root", outer, requires=[op("require")], ensures=[op("ensure")])
        result = report(root, fn("unreachable", op("unused")))
        self.assertEqual(result["bound"]["effects"]["process.stdout.write"], 4)
        self.assertEqual(
            {row["expression"] for row in result["sites"]},
            {"outer", "inner", "require", "ensure"},
        )

    def test_undeclared_capability_duplicate_ids_and_unsupported_schema(self):
        self.assertEqual(
            report(fn("root", op("site"), declared=()))["bound"]["status"], "unknown"
        )
        with self.assertRaises(ValueError):
            report(fn("root", block("body", op("dup"), op("dup"))))
        with self.assertRaises(ValueError):
            effects.build(
                effects.review.encode(
                    {
                        "schema": "future",
                        "view": {"kind": "module"},
                        "revision": "sha256:x",
                        "nodes": [],
                    }
                ),
                b"",
                "b",
                "root",
            )
        with self.assertRaises(ValueError):
            effects.limits_from_bytes(b'{"a":1,"a":2}')
        for raw in (b'{"a":true}', b'{"a":-1}', b'{"a":1.0}'):
            with self.assertRaises(ValueError):
                effects.limits_from_bytes(raw)

    def test_minimum_excludes_optional_paths_and_contracts(self):
        for op_name in ("&&", "||"):
            lazy = expr(
                "lazy",
                "binary",
                op=op_name,
                left=expr("left", "bool", value=False),
                right=op("right"),
            )
            result = report(
                fn("root", lazy, requires=[op("pre")], ensures=[op("post")])
            )
            row = effects.minimum_decision(result, {"process.stdout.write": 1})[0]
            self.assertEqual(
                (row["lower"], row["upper"], row["status"]), (0, 3, "inconclusive")
            )
            self.assertEqual(
                effects.minimum_decision(result, {"other": 0})[0]["status"], "unknown"
            )
        recursive = report(fn("root", call("self", "root")))
        self.assertEqual(
            effects.minimum_decision(recursive, {"process.stdout.write": 1})[0][
                "status"
            ],
            "unknown",
        )

    def test_typed_import_authority_and_unknown_policy(self):
        imp = {
            "kind": "import",
            "id": "opaque",
            "effects": ["process.stdout.write"],
            "required_authority": ["process"],
        }
        call_site = expr(
            "native", "native_rust_import_call", args=[], **{"import": "opaque"}
        )
        result = report(fn("root", call_site), imp)
        self.assertEqual(result["bound"]["status"], "unknown")
        self.assertEqual(result["sites"][0]["required_effects"], imp["effects"])
        self.assertEqual(
            result["sites"][0]["required_authority"], imp["required_authority"]
        )
        known = report(fn("root", op("out")))
        rows = effects.decision(
            known, {"process.stderr.write": 0, "process.stout.write": 0}
        )
        self.assertEqual(rows[0]["upper"], 0)
        self.assertEqual(rows[1]["status"], "unknown")
        self.assertIsNone(rows[1]["upper"])

    def test_multiplication_saturates_to_unknown(self):
        levels = [
            fn(
                "root" if i == 0 else str(i),
                block(f"body{i}", call(f"a{i}", str(i + 1)), call(f"b{i}", str(i + 1))),
            )
            for i in range(20)
        ]
        result = report(*levels, fn("20", op("single")))
        self.assertIn("count_limit", result["unknown"])
        self.assertIsNone(result["bound"]["effects"])

    def test_brief_keeps_policy_when_sites_omitted(self):
        value = report(fn("root", block("body", op("site"))))
        value["policy"] = effects.decision(value, {"process.stdout.write": 0})
        full = json.loads(effects.brief(value, 10000))
        size = len(effects.review.encode({**full, "sites": [], "omitted": 1}))
        small = json.loads(effects.brief(value, size))
        self.assertEqual(small["policy"][0]["status"], "above_static_limit")
        self.assertEqual(small["omitted"], 1)
        with self.assertRaises(ValueError):
            effects.brief(value, 1)


@unittest.skipUnless(
    os.environ.get("SPX") and os.environ.get("SEMAPRAX_EFFECTS_SCRATCH"),
    "set SPX and SEMAPRAX_EFFECTS_SCRATCH",
)
class Live(unittest.TestCase):
    def test_real_stdout_graph_policy_and_stale_replay(self):
        scratch = Path(os.environ["SEMAPRAX_EFFECTS_SCRATCH"])
        compiler = Path(os.environ["SPX"])
        source = """module test.stdout_transcript;
permit { process.stdout.write }
@id("app.main")
fn main() -> i64 uses { process.stdout.write } {
    let data = [65u8, 0u8, 66u8];
    let view = array_as_slice(data);
    let written = stdout_write(view);
    if written == 3usize { 7 } else { 0 }
}
"""
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            path, limits = Path(root) / "sample.spx", Path(root) / "limits.json"
            path.write_text(source)
            limits.write_text('{"process.stdout.write":1}\n')
            value, status = effects.generate(
                compiler, path, "app.main", limits, scratch
            )
            self.assertEqual(status, 0)
            self.assertEqual(value["bound"]["effects"]["process.stdout.write"], 1)
            min_only, rc = effects.generate(
                compiler, path, "app.main", None, scratch, limits
            )
            self.assertEqual(
                (rc, min_only["policy"], min_only["limits_sha256"]), (0, [], None)
            )
            self.assertEqual(
                min_only["minimum_policy"][0]["status"], "meets_static_minimum"
            )
            both, rc = effects.generate(
                compiler, path, "app.main", limits, scratch, limits
            )
            self.assertEqual(rc, 0)
            self.assertEqual(
                json.loads(effects.brief(both, 4096))["minimum_policy"],
                min_only["minimum_policy"],
            )
            two = Path(root) / "two.json"
            two.write_text('{"process.stdout.write":2}\n')
            with self.assertRaisesRegex(ValueError, "minimum exceeds"):
                effects.generate(compiler, path, "app.main", limits, scratch, two)
            receipt = Path(root) / "receipt.json"
            receipt.write_bytes(effects.review.encode(value))
            cmd = [
                sys.executable,
                "-I",
                "-B",
                str(Path(effects.__file__)),
                "--compiler",
                str(compiler),
                "--source",
                str(path),
                "--root",
                "app.main",
                "--limits",
                str(limits),
                "--scratch",
                str(scratch),
                "--verify",
                str(receipt),
            ]
            valid = subprocess.run(cmd, capture_output=True, timeout=180)
            self.assertEqual(valid.returncode, 0, valid.stderr)
            limits.write_text('{"process.stdout.write":0}\n')
            stale = subprocess.run(cmd, capture_output=True, timeout=180)
            self.assertEqual(stale.returncode, 1)
            self.assertEqual(stale.stdout, b"")
