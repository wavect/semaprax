#!/usr/bin/env python3
"""Opt-in explicit generic property instance and receipt CLI regressions."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module property.instances;
@id("prop.identity") fn identity<T>(value:T)->T
    ensures result == value
{ value }
@id("prop.first") fn first<T, U>(left:T, right:U)->T
    ensures result == left
{ left }
@id("prop.swap") fn swap<T, U>(left:T, right:U)->U
    ensures result == right
{ first<U, T>(right, left) }
@id("prop.filtered") fn filtered<T>(value:T)->T
    requires false
    ensures result == value
{ value }
@id("prop.choose") fn choose<T>(first:T, second:T)->T
    ensures result == first
{ second }
@id("prop.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class PropertyInstances(unittest.TestCase):
    def test_explicit_instances_receipts_refusals_and_replay(self):
        with tempfile.TemporaryDirectory(
            prefix="property-instances-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(SOURCE)

            def run(code, *args):
                out = subprocess.run(
                    [SPX, "properties", str(source), *map(str, args)],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout, out.stderr))
                if code == 2 or (code == 1 and "--verify" in args):
                    self.assertEqual(out.stdout, b"")
                    return out.stdout, None
                return out.stdout, json.loads(out.stdout)

            _, bulk = run(0, "--max-cases", "1")
            original = next(
                row for row in bulk["functions"] if row["stable_id"] == "prop.identity"
            )
            self.assertEqual(
                (original["outcome"], original["reason"]),
                ("deferred", "generic_function"),
            )
            choices = (
                "--instance",
                "prop.identity",
                "i64",
                "--instance",
                "prop.identity",
                "bool",
                "--instance",
                "prop.swap",
                "i64,bool",
                "--max-cases",
                "16",
                "--seed",
                "7",
            )
            raw, result = run(0, *choices, "--strict")
            self.assertEqual(result["schema"], "semaprax.property-instances.v1")
            self.assertEqual(result["status"], "passed")
            rows = result["instances"]
            self.assertEqual(
                [(r["template"], r["type_arguments"]) for r in rows],
                [
                    ("prop.identity", ["i64"]),
                    ("prop.identity", ["bool"]),
                    ("prop.swap", ["i64", "bool"]),
                ],
            )
            self.assertEqual(len({r["instance"] for r in rows}), 3)
            for row in rows:
                self.assertEqual(row["status"], "passed")
                self.assertGreater(row["attempted"], 0)
                self.assertEqual(row["attempted"], row["passed"])
                self.assertEqual(row["filtered"], 0)
                self.assertIsNone(row["failure"])
            receipt.write_bytes(raw)
            replay, _ = run(0, *choices, "--strict", "--verify", receipt)
            self.assertEqual(replay, raw)
            run(
                1,
                "--instance",
                "prop.identity",
                "bool",
                "--max-cases",
                "16",
                "--seed",
                "7",
                "--verify",
                receipt,
            )
            source.write_text(SOURCE.replace("{ second }", "{ first }"))
            run(1, *choices, "--verify", receipt)
            source.write_text(SOURCE.replace("{ value }", "{ value }\n", 1))
            run(1, *choices, "--verify", receipt)
            source.write_text(SOURCE)
            for args in [
                ("--instance", "prop.identity"),
                ("--instance", "prop.identity", "i64,bool"),
                ("--instance", "prop.identity", "string"),
                ("--instance", "missing", "bool"),
                ("--instance", "prop.main", "bool"),
                (
                    "--instance",
                    "prop.identity",
                    "i64",
                    "--instance",
                    "prop.identity",
                    "i64",
                ),
                ("--instance", "prop.identity", "bool", "--max-cases", "0"),
                ("--instance", "prop.identity", "bool", "--max-cases", "4097"),
            ]:
                run(2, *args)

            _, filtered = run(
                1,
                "--instance",
                "prop.filtered",
                "bool",
                "--instance",
                "prop.identity",
                "i64",
                "--max-cases",
                "4",
                "--strict",
            )
            self.assertEqual(filtered["instances"][1]["status"], "passed")
            self.assertEqual(filtered["status"], "incomplete")
            row = filtered["instances"][0]
            self.assertGreater(row["filtered"], 0)
            self.assertEqual(row["passed"], 0)
            self.assertIsNone(row["failure"])

            bad_bytes, bad = run(
                1, "--instance", "prop.choose", "bool", "--max-cases", "16", "--strict"
            )
            self.assertEqual(bad["status"], "failed")
            failure = bad["instances"][0]["failure"]
            self.assertEqual(failure["phase"], "ensures")
            self.assertEqual(failure["clause"], 0)
            self.assertEqual(len(failure["arguments"]), 2)
            self.assertNotEqual(failure["arguments"][0], failure["arguments"][1])
            receipt.write_bytes(bad_bytes)
            replayed, _ = run(
                0,
                "--instance",
                "prop.choose",
                "bool",
                "--max-cases",
                "16",
                "--verify",
                receipt,
            )
            self.assertEqual(replayed, bad_bytes)
            self.assertEqual(source.read_text(), SOURCE)

    def test_scalar_lattice(self):
        with tempfile.TemporaryDirectory(
            prefix="property-lattice-", dir=TMPDIR
        ) as work:
            source = Path(work) / "input.spx"
            source.write_text(SOURCE)
            command = [SPX, "properties", str(source)]
            types = ["i32", "u8", "usize", "char", "f32", "f64"]
            for ty in types:
                command.extend(["--instance", "prop.identity", ty])
            out = subprocess.run(
                command + ["--strict", "--max-cases", "12"],
                cwd=work,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
            self.assertEqual(
                [
                    (r["type_arguments"], r["passed"])
                    for r in json.loads(out.stdout)["instances"]
                ],
                [([ty], 12) for ty in types],
            )


if __name__ == "__main__":
    unittest.main()
