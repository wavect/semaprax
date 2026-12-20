"""Strict witness replay checks, including candidate refusal and drift."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import regression as reg

HERE = Path(__file__).resolve().parent
PORTS = HERE.parents[1] / "benchmarks/cross-language-v1/kodo/property_comparison"
SPX = os.getenv("SPX")
WITNESS = os.getenv("WITNESS")
ROOT = "probe.identity"
OPTIONS = [
    "--range",
    "x=0..1000",
    "--seed",
    "42",
    "--max-cases",
    "16",
    "--max-probes",
    "256",
]


class Consumer(unittest.TestCase):
    def test_receipt_is_not_an_argument_source(self):
        with self.assertRaisesRegex(ValueError, "stale property"):
            reg.reduced(b"{}", b"not a command", b"", ROOT, {}, {})

    def test_interpreter_status_and_byte_binding(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "probe.spx").write_bytes(b"fixture")
            body = {
                "function": {"stable_id": ROOT, "name": "identity"},
                "source": {
                    "revision": "test",
                    "sha256": reg.framed(b"semaprax.interpret.source.v1", b"fixture"),
                },
                "arguments": [{"index": 0, "type": "i64", "value": "101", "name": "x"}],
                "outcome": reg.POST,
            }

            def check(data, code=1):
                payload = json.dumps(data, separators=(",", ":")).encode()
                envelope = {
                    "schema": "semaprax.interpret.v1",
                    "bytes": len(payload),
                    "digest": reg.framed(b"semaprax.interpret.payload.v1", payload),
                    "payload": data,
                }
                wire = json.dumps(envelope, separators=(",", ":")).encode() + b"\n"
                with patch.object(reg, "run", return_value=(code, wire)):
                    return reg.evaluate(
                        "tool",
                        folder,
                        b"fixture",
                        dict(revision="test"),
                        dict(
                            id=ROOT,
                            name="identity",
                            params=[dict(name="x", type_id="i64")],
                        ),
                        ["101"],
                    )

            self.assertEqual(check(body)["outcome"], reg.POST)
            for changed in [
                dict(arguments=[]),
                dict(function=dict(body["function"], stable_id="wrong")),
                dict(source=dict(body["source"], revision="stale")),
                dict(arguments=[dict(body["arguments"][0], value="102")]),
            ]:
                with self.assertRaises(ValueError):
                    check(dict(body, **changed))
            with self.assertRaises(ValueError):
                check(body, 0)


@unittest.skipUnless(SPX and WITNESS, "set SPX and WITNESS to run the paired tools")
class Live(unittest.TestCase):
    def test_exact_case_and_mutations(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            broken = PORTS / "broken.spx"
            evidence = path / "witness.json"
            original = subprocess.check_output(
                [WITNESS, broken, ROOT, *OPTIONS], timeout=60
            )
            evidence.write_bytes(original)

            def run(expected, candidate=None):
                cmd = [
                    sys.executable,
                    "-I",
                    "-B",
                    HERE / "regression.py",
                    broken,
                    "--root",
                    ROOT,
                    "--witness",
                    WITNESS,
                    "--compiler",
                    SPX,
                    "--receipt",
                    evidence,
                    *OPTIONS,
                ]
                if candidate is not None:
                    cmd += ["--candidate", candidate]
                result = subprocess.run(cmd, capture_output=True, timeout=90)
                self.assertEqual(result.returncode, expected, result.stderr)
                if expected == 1:
                    self.assertFalse(result.stdout)
                    return result.stderr
                self.assertFalse(result.stderr)
                return json.loads(result.stdout)

            self.assertEqual(run(3)["status"], "reproduced")
            self.assertEqual(run(3, broken)["status"], "postcondition_failure")
            valid = PORTS / "valid.spx"
            report = run(0, valid)
            self.assertEqual(report["arguments"], ["101"])
            self.assertEqual(report["candidate"]["outcome"]["value"], "101")
            changed = path / "changed.spx"
            for replacement in [
                "",
                "ensures true",
                "requires x > 101 ensures result == x",
            ]:
                changed.write_text(
                    valid.read_text().replace("ensures result == x", replacement)
                )
                self.assertIn(b"changed reachable interface", run(1, changed))
            changed.write_text(
                valid.read_text().replace("    x\n", "    x / (x - 101)\n")
            )
            self.assertEqual(run(4, changed)["status"], "other_failure")
            changed.write_text(
                valid.read_text()
                .replace("    x\n", "    helper(x)\n")
                .replace(
                    '@id("app.main")',
                    '@id("probe.helper") fn helper(x: i64) -> i64 { x }\n@id("app.main")',
                )
            )
            self.assertIn(b"changed reachable interface", run(1, changed))
            evidence.write_bytes(original.replace(b'"101"', b'"102"'))
            self.assertIn(b"exact live failing receipt", run(1, valid))

    def test_contract_helper_implementation_is_part_of_the_guard(self):
        source = (
            (PORTS / "broken.spx")
            .read_bytes()
            .replace(b"ensures result == x", b"ensures pred(result, x)")
            .replace(
                b'@id("probe.identity")',
                b'@id("probe.leaf") fn leaf(v: i64, x: i64) -> bool { v == x }\n'
                b'@id("probe.pred") fn pred(v: i64, x: i64) -> bool { leaf(v, x) }\n'
                b'@id("probe.identity")',
            )
        )
        tool = Path(SPX)
        digest = reg.file_digest(tool)

        def guard(text):
            return reg.checked(tool, text, ROOT, digest)[0]["interface"]

        before = guard(source)
        self.assertNotEqual(guard(source.replace(b"v == x", b"true")), before)
        self.assertEqual(guard(source.replace(b"x - 1", b"x")), before)
