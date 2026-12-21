"""Cross-partition checks using the real structured HIR adapter."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import linked_wide as wide

ADAPTER = os.environ.get("SPX_LINKED_HIR")
SCRATCH = os.environ.get("SEMAPRAX_AUDIT_SCRATCH")
encode, decode = wide.review.encode, wide.review.decode


def source(n):
    fields = "".join(f' @id("w.r.x{i:02}") x{i:02}: i64,\n' for i in range(n))
    return (
        f'module example;\n@id("w.r") record Rec {{\n{fields}}}\n'
        '@id("w.f") fn inspect(r: Rec) -> i64 { if r.x15 > 0 { r.x16 } else { r.x00 } }\n'
        '@id("w.main") fn main() -> i64 { 0 }\n'
    ).encode()


@unittest.skipUnless(ADAPTER and SCRATCH, "requires linked HIR adapter")
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=SCRATCH)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.src = self.root / "wide.spx"
        self.src.write_bytes(source(17))
        self.checked = self.subject()
        self.sink = dict(kind="return")
        self.policy = wide.describe(self.checked[0], "w.f", self.sink)["template"]
        self.policy["labels"] = [[f"s{i}"] for i in range(17)]
        self.policy["allow"] = [dict(data=["s0"], control=["s15"])]

    def subject(self):
        return wide.linked.checked(
            Path(ADAPTER), self.src, self.root, structured=True, interfaces=True
        )

    def invoke(self, code, *extra):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                wide.__file__,
                "--adapter",
                ADAPTER,
                "--source",
                self.src,
                "--scratch",
                self.root,
                *extra,
            ],
            capture_output=True,
            timeout=30,
        )
        self.assertEqual(result.returncode, code, result.stderr)
        if code == 2:
            self.assertFalse(result.stdout)
        return result.stdout

    def test_visit_and_global_indexes(self):
        with self.assertRaisesRegex(ValueError, "source limit"):
            wide.labels.describe(self.checked[0], "w.f", self.sink)
        result = wide.analyze(self.checked, encode(self.policy))
        self.assertEqual(
            result["evaluation"],
            dict(
                decision="deny",
                visits=[1],
                routes=[
                    [0, 0, "data", "s0", 1, True],
                    [0, 15, "control", "s15", 1, True],
                    [0, 16, "data", "s16", 1, False],
                ],
            ),
        )
        compact = wide.render(result, True)
        self.assertEqual(decode(compact)["denied"], [[0, 16, "data", "s16", 1]])
        with self.assertRaisesRegex(ValueError, "byte budget"):
            wide.render(result, True, len(compact) - 1)
        self.policy["allow"][0]["data"].append("s16")
        self.assertEqual(
            wide.analyze(self.checked, encode(self.policy))["evaluation"]["decision"],
            "no_violation",
        )

    def test_bad_inventory_and_drift(self):
        fn = wide.shared._partition

        def changed(*args):
            trace = fn(*args)
            if len(trace["sources"]) == 1:
                trace["rows"][0]["boundaries"] += 1
            return trace

        with (
            patch.object(wide.shared, "_partition", side_effect=changed),
            self.assertRaisesRegex(ValueError, "visit drift"),
        ):
            wide.analyze(self.checked, encode(self.policy))
        for fields in (
            dict(labels=self.policy["labels"][:-1]),
            dict(interface="wrong"),
            dict(require_visit=1),
            dict(schema=wide.labels.POLICY),
        ):
            with self.assertRaises(ValueError):
                wide.analyze(self.checked, encode(self.policy | fields))
        self.src.write_bytes(source(64).replace(b"(r: Rec)", b"(r: Rec, extra: i64)"))
        with self.assertRaisesRegex(ValueError, "source limit"):
            wide.describe(self.subject()[0], "w.f", self.sink)

    def test_cli_rechecks_exact_bytes(self):
        template = decode(self.invoke(0, "--describe", "w.f"))["template"]
        self.assertEqual(template["interface"], self.policy["interface"])
        spec, receipt = self.root / "spec", self.root / "receipt"
        spec.write_bytes(encode(self.policy))
        args = ["--policy", spec, "--compact"]
        data = self.invoke(1, *args)
        receipt.write_bytes(data)
        self.assertEqual(data, self.invoke(1, *args, "--verify", receipt))
        self.src.write_bytes(self.src.read_bytes() + b"\n")
        self.invoke(2, *args, "--verify", receipt)
        self.invoke(2, *args, "--max-bytes", "1")
        self.invoke(2, *args, "--policy", spec)
