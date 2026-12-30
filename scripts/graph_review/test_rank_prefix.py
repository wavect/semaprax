"""Opt-in real-compiler checks for selected scalar induction rank prefixes."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX")
MUTUAL = """module rank;
@id("rank.left")
fn left(n: i64, flag: bool, payload: i64) -> i64
    requires n >= 0
    ensures result == payload
{
    if n == 0 { payload } else { right(n - 1, flag, payload) }
}
@id("rank.right")
fn right(n: i64, flag: bool, payload: i64) -> i64
    requires n >= 0
    ensures result == payload
{
    if n == 0 { payload } else { left(n - 1, flag, payload) }
}
@id("app.main")
fn main() -> i64 ensures result == -7 { left(2, true, -7) }
"""
TWO = """module rank;
@id("rank.walk")
fn walk(rows: i64, flag: bool, col: i64, payload: i64) -> i64
    requires rows >= 0 && col >= 0
    ensures result == payload
{
    if rows == 0 { payload } else { if col > 0 { walk(rows, flag, col - 1, payload) } else { walk(rows - 1, flag, 3, payload) } }
}
@id("app.main")
fn main() -> i64 ensures result == -7 { walk(2, false, 3, -7) }
"""
STALLED = """module rank;
@id("rank.walk")
fn walk(rows: i64, flag: bool, col: i64, payload: i64) -> i64
    requires rows >= 0 && col >= 0 && payload >= 0
    ensures result == 0
{
    if rows == 0 { 0 } else { if col > 0 && payload > 0 { walk(rows, flag, col, payload - 1) } else { walk(rows - 1, flag, 3, payload) } }
}
@id("app.main")
fn main() -> i64 ensures result == 0 { walk(2, false, 3, 5) }
"""
ONE = """module rank;
@id("rank.one")
fn one(n: i64, flag: bool) -> i64
    requires n >= 0
    ensures result == 0
{
    if n == 0 { 0 } else { one(n - 1, flag) }
}
@id("app.main")
fn main() -> i64 ensures result == 0 { one(2, true) }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class LiveRankPrefix(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()
        self.source = self.work / "rank.spx"

    def run_check(self, text, status, *options):
        self.source.write_text(text)
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "verify_contracts.py",
                "--compiler",
                SPX,
                "--scratch",
                self.work,
                *(
                    []
                    if "--batch" in options or "--rust-source" in options
                    else ["--source", self.source]
                ),
                *map(str, options),
            ],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, status, (proc.stderr, proc.stdout[-900:]))
        if status == 2:
            self.assertEqual(proc.stdout, b"")
            self.assertTrue(proc.stderr)
            return None
        self.assertEqual(proc.stderr, b"")
        return json.loads(proc.stdout)

    def test_variant_prefix_receipt_and_options(self):
        source = (HERE / "variant-grid.spx").read_text()
        prefix = "--variant-rank-prefix"
        induction = "--variant-induction"
        options = (induction, prefix, "2")
        result = self.run_check(source, 0, *options)
        self.assertEqual(result["variant_rank_prefix"], 2)
        scan = next(row for row in result["functions"] if row["id"] == "grid.scan")
        self.assertEqual(scan["rank"], [0])
        receipt = self.work / "full.json"
        receipt.write_bytes(
            (json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n").encode()
        )
        brief = self.run_check(source, 0, *options, "--verify", receipt, "--compact")
        self.assertEqual(brief["variant_rank_prefix"], 2)
        verdict = self.run_check(source, 0, *options, "--verify", receipt, "--verdict")
        self.assertEqual(verdict["items"][0]["variant_rank_prefix"], 2)
        # Default has the same two columns and also succeeds. It must still
        # reject a receipt bound to an explicit width.
        self.run_check(source, 2, induction, "--verify", receipt)
        self.run_check(source, 2, induction, prefix, "1", "--verify", receipt)
        for args in (
            (prefix, "1"),
            (induction, prefix, "0"),
            (induction, prefix, "5"),
            (*options, prefix, "2"),
            (*options, "--rank-prefix", "1"),
            (*options, "--batch", self.source),
        ):
            with self.subTest(args=args):
                self.run_check(source, 2, *args)

    def test_rank_prefix_mutual_signed_columns_and_receipt(self):
        result = self.run_check(MUTUAL, 0, "--rank-prefix", "1")
        self.assertEqual(result["rank_prefix"], 1)
        for row in result["functions"]:
            if row["id"] in ("rank.left", "rank.right"):
                self.assertEqual(row["rank"], [0])
                self.assertEqual(row["component"], ["rank.left", "rank.right"])
                self.assertEqual(row["status"], "proved")
        receipt = self.work / "full.json"
        receipt.write_bytes(
            (json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n").encode()
        )
        brief = self.run_check(
            MUTUAL, 0, "--rank-prefix", "1", "--verify", receipt, "--compact"
        )
        self.assertEqual(brief["rank_prefix"], 1)
        verdict = self.run_check(
            MUTUAL, 0, "--rank-prefix", "1", "--verify", receipt, "--verdict"
        )
        self.assertEqual(verdict["items"][0]["rank_prefix"], 1)
        self.run_check(MUTUAL, 2, "--rank-prefix", "2", "--verify", receipt)

    def test_rank_prefix_two_columns_and_stalled_ignored_payload(self):
        good = self.run_check(TWO, 0, "--rank-prefix", "2")
        self.assertEqual(good["rank_prefix"], 2)
        row = next(r for r in good["functions"] if r["id"] == "rank.walk")
        self.assertEqual(row["rank"], [0, 2])
        self.assertEqual(row["status"], "proved")
        for text, prefix in ((TWO, "1"), (STALLED, "2")):
            with self.subTest(prefix=prefix, text=text):
                report = self.run_check(text, 4, "--rank-prefix", prefix)
                row = next(r for r in report["functions"] if r["id"] == "rank.walk")
                self.assertEqual(row["status"], "incomplete")
                self.assertTrue(
                    any(
                        o["phase"] == "decrease" and o["status"] == "incomplete"
                        for o in row["obligations"]
                    )
                )

    def test_rank_prefix_insufficient_and_invalid_options(self):
        report = self.run_check(ONE, 4, "--rank-prefix", "2")
        self.assertEqual(report["rank_prefix"], 2)
        self.assertEqual(
            next(r for r in report["functions"] if r["id"] == "rank.one")["status"],
            "incomplete",
        )
        for options in (
            ("--rank-prefix", "0"),
            ("--rank-prefix", "5"),
            ("--rank-prefix", "-1"),
            ("--rank-prefix", "bad"),
            ("--rank-prefix", "1", "--rank-prefix", "2"),
        ):
            with self.subTest(options=options):
                self.run_check(ONE, 2, *options)
        self.run_check(
            'module rank; @id("app.main") fn main() -> i64 ensures result == 0 { 0 }',
            2,
            "--rank-prefix",
            "1",
        )
        self.run_check(
            (HERE / "variant-induction.spx").read_text(),
            2,
            "--variant-induction",
            "--rank-prefix",
            "1",
        )
        self.run_check(ONE, 2, "--rank-prefix", "1", "--batch", self.source)
        self.run_check(ONE, 2, "--rank-prefix", "1", "--rust-source", self.source)


if __name__ == "__main__":
    unittest.main()
