"""Cross-partition regressions on fresh compiler outputs."""

from copy import deepcopy
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import linked_wide_delta as delta
from test_linked_wide import ADAPTER, SCRATCH, source, encode, decode


@unittest.skipUnless(ADAPTER and SCRATCH, "requires linked HIR adapter")
class Comparison(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=SCRATCH)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.src = self.root / "sample.spx"
        self.src.write_bytes(source(17))
        self.checked = delta.wide.linked.checked(
            Path(ADAPTER), self.src, self.root, structured=True, interfaces=True
        )
        self.left = delta.wide.describe(self.checked[0], "w.f", dict(kind="return"))[
            "template"
        ]
        self.left.update(
            labels=[[f"s{i}"] for i in range(17)],
            allow=[dict(data=["s0", "s16"], control=["s15"])],
            require_visit=True,
        )
        self.before = delta.wide.analyze(self.checked, encode(self.left))

    def test_global_ids_and_unused_permissions(self):
        new = deepcopy(self.left)
        new["require_visit"] = False
        new["labels"][16] = ["private"]
        new["allow"][0]["data"].append("unused")
        after = delta.wide.analyze(self.checked, encode(new))
        result = delta.compare(
            self.before, after, deny_widening=True, deny_increase=True
        )
        self.assertEqual(result["reasons"], ["forbidden", "widened", "increased"])
        self.assertEqual(
            result["delta"],
            dict(
                changes=[
                    [0, 16, "data", "private", 0, 1, None, False],
                    [0, 16, "data", "s16", 1, 0, True, None],
                ],
                visits=[],
                newly_forbidden=[0],
                widened=[
                    ["allowance_added", 0, "data", "unused"],
                    ["classification_dropped", 16, None, "s16"],
                    ["visit_requirement_dropped", None, None, None],
                ],
            ),
        )
        after["interface"] = {}
        with self.assertRaisesRegex(ValueError, "incompatible"):
            delta.compare(self.before, after)

    def test_real_source_change(self):
        self.src.write_bytes(source(17).replace(b"r.x16 }", b"r.x01 }"))
        after = delta.wide.analyze(
            delta.wide.linked.checked(
                Path(ADAPTER), self.src, self.root, structured=True, interfaces=True
            ),
            encode(self.left),
        )
        diff = delta.compare(self.before, after)["delta"]
        self.assertEqual([r[1] for r in diff["changes"]], [1, 16])
        self.assertEqual(diff["newly_forbidden"], [0])

    def test_exact_replay_and_refusals(self):
        before, policy, receipt = [
            self.root / name for name in ("before", "after", "receipt")
        ]
        before.write_bytes(encode(self.left))
        self.left["allow"][0]["control"].append("unused")
        policy.write_bytes(encode(self.left))

        def invoke(code, *extra):
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    delta.__file__,
                    "--adapter",
                    ADAPTER,
                    "--scratch",
                    self.root,
                    "--before",
                    self.src,
                    "--source",
                    self.src,
                    "--before-policy",
                    before,
                    "--policy",
                    policy,
                    *extra,
                ],
                capture_output=True,
                timeout=60,
            )
            self.assertEqual(proc.returncode, code, proc.stderr)
            if code == 2:
                self.assertFalse(proc.stdout)
            return proc.stdout

        self.assertEqual(decode(invoke(0))["reasons"], [])
        full = invoke(1, "--deny-widening")
        receipt.write_bytes(full)
        flags = ["--deny-widening", "--compact", "--verify", receipt]
        compact = decode(invoke(1, *flags))
        self.assertEqual(compact["full_digest"], delta.review.digest(full))
        self.assertEqual(compact["rows"][0][0], ["widened"])
        invoke(2, *flags, "--max-bytes", "1")
        receipt.write_bytes(full + b" ")
        invoke(2, *flags)
        receipt.write_bytes(full)
        before.write_bytes(before.read_bytes() + b" ")
        invoke(2, *flags)
        policy.write_bytes(b"{}")
        invoke(2)
