#!/usr/bin/env python3
"""Opt-in checked standalone interface diff CLI regression."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
FUNCTION = """module demo;
@id("demo.value") fn value(x: i64) -> i64 ensures result >= 0 { 0 }
@id("demo.main") fn main() -> i64 { 0 }
"""
VARIANT = """module demo;
@id("demo.choice") variant Choice {
    @id("demo.none") Empty,
    @id("demo.some") Filled { @id("demo.value") value: i64, },
}
@id("demo.main") fn main() -> i64 { 0 }
"""
RECORD = """module demo;
@id("demo.item") record Item { @id("demo.item.count") count: i64, }
@id("demo.main") fn main() -> i64 { 0 }
"""
EFFECT = """module demo;
permit { process.stdout.write }
@id("demo.action") fn action() -> i64 { 0 }
@id("demo.main") fn main() -> i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class InterfaceDiff(unittest.TestCase):
    def test_checked_interface_classification_and_budget(self):
        with tempfile.TemporaryDirectory(prefix="interface-diff-", dir=TMPDIR) as tmp:
            root = Path(tmp).resolve()
            before, after = root / "before.spx", root / "after.spx"

            def compare(old, new, code=0, *extra):
                before.write_text(old)
                after.write_text(new)
                result = subprocess.run(
                    [SPX, "doc", "--diff", str(before), str(after), *extra],
                    cwd=root,
                    capture_output=True,
                    timeout=60,
                )
                self.assertEqual(
                    result.returncode, code, (result.stdout, result.stderr)
                )
                return result

            def verdict(old, new, expected, identity=None):
                result = compare(old, new)
                report = json.loads(result.stdout)
                self.assertEqual(report["schema"], "semaprax.interface-diff.v1")
                self.assertEqual(report["verdict"], expected)
                self.assertIsInstance(report["changes"], list)
                if identity is not None:
                    change = next(
                        row for row in report["changes"] if row["id"] == identity
                    )
                    self.assertIsInstance(change["reasons"], list)
                    self.assertTrue(change["reasons"])
                    self.assertTrue(
                        all(isinstance(reason, str) for reason in change["reasons"])
                    )
                    self.assertIn("before", change)
                    self.assertIn("after", change)
                return result.stdout

            body = FUNCTION.replace(
                "ensures result >= 0 { 0 }", "ensures result >= 0 { 1 }"
            )
            same = verdict(FUNCTION, body, "unchanged")
            self.assertEqual(same, verdict(FUNCTION, body, "unchanged"))
            verdict(
                FUNCTION,
                FUNCTION + '@id("demo.extra") fn extra() -> i64 { 1 }\n',
                "additive",
                "demo.extra",
            )
            verdict(
                FUNCTION,
                FUNCTION.replace("fn value(", "fn renamed("),
                "breaking",
                "demo.value",
            )
            verdict(
                VARIANT,
                VARIANT.replace(
                    '    @id("demo.none") Empty,',
                    '    @id("demo.none") Empty,\n    @id("demo.other") Other,',
                ),
                "breaking",
                "demo.choice",
            )
            verdict(
                RECORD,
                RECORD.replace("count: i64", "count: bool"),
                "breaking",
                "demo.item",
            )
            verdict(
                EFFECT,
                EFFECT.replace(
                    "fn action() -> i64 { 0 }",
                    'fn action() -> i64 uses { process.stdout.write } { println("x"); 0 }',
                ),
                "breaking",
                "demo.action",
            )
            verdict(
                FUNCTION,
                FUNCTION.replace("result >= 0", "result >= 1"),
                "review",
                "demo.value",
            )
            old = FUNCTION + '@id("demo.identity") fn identity<T>(x:T)->T { x }\n'
            new = old.replace("identity<T>(x:T)->T", "identity<U>(x:U)->U")
            generic = json.loads(verdict(old, new, "breaking", "demo.identity"))
            self.assertEqual(len(generic["changes"]), 1)
            self.assertIn(
                "generic_parameters_changed", generic["changes"][0]["reasons"]
            )
            changed = json.loads(
                verdict(
                    VARIANT,
                    VARIANT.replace("value: i64", "value: bool"),
                    "breaking",
                    "demo.choice",
                )
            )
            self.assertIn("members_changed", changed["changes"][0]["reasons"])
            self.assertEqual(
                changed["changes"][0]["after"]["members"][-1]["id"], "demo.value"
            )
            digest = "sha256:" + hashlib.sha256(FUNCTION.encode()).hexdigest()
            self.assertEqual(json.loads(same)["before_digest"], digest)
            self.assertEqual(
                compare(
                    FUNCTION,
                    body,
                    0,
                    "--expect-before",
                    digest,
                    "--max-bytes",
                    str(len(same)),
                ).stdout,
                same,
            )
            stale = json.loads(
                compare(body, FUNCTION, 1, "--expect-before", digest).stdout
            )
            self.assertEqual(
                (stale["verdict"], stale["reason"]), ("unavailable", "stale_digest")
            )
            unavailable = json.loads(compare(FUNCTION, "module broken; fn", 1).stdout)
            self.assertEqual(unavailable["schema"], "semaprax.interface-diff.v1")
            self.assertEqual(unavailable["verdict"], "unavailable")
            denied = compare(FUNCTION, FUNCTION, 2, "--max-bytes", "8")
            self.assertEqual(denied.stdout, b"")


if __name__ == "__main__":
    unittest.main()
