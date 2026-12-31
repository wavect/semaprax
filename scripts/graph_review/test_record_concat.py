"""Opt-in exact string-concatenation proofs over optional record fields."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = r"""module concatproof;
@id("concatproof.doc") record Doc { @id("concatproof.title") title: Option<string>, }
@id("concatproof.check") fn check(d: own Doc)->bool
    ensures result == true
{
    match own d {
        Doc { title } => match own title {
            Some(text) => if string_len(text) <= 64 {
                let joined = string_concat("é", text);
                string_starts_with(joined, "é") && string_contains(joined, "é")
                    && string_concat("é", "a") == "éa"
                    && string_concat("", "") == ""
                    && string_concat("é", "a") != string_concat("ê", "a")
                    && string_concat("é", "\u{0}") == "é\u{0}"
                    && string_concat("e", "\u{301}") != "é"
            } else { true },
            None => true,
        },
    }
}
@id("app.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecordConcat(unittest.TestCase):
    def test_concat_exact_bytes_and_replayed_failure(self):
        with tempfile.TemporaryDirectory(prefix="record-concat-") as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, good = run(SOURCE, 0)
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["authority"], "none")
            row = next(
                r
                for r in good["analysis"]["functions"]
                if r["id"] == "concatproof.check"
            )
            self.assertEqual(row["status"], "proved")
            receipt.write_bytes(raw)
            replay, _ = run(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            run(SOURCE + "\n", 2, "--replay", receipt)

            # Both expressions have the same UTF-8 byte length but differ in content.
            wrong = SOURCE.replace(
                'string_concat("é", "a") != string_concat("ê", "a")',
                'string_concat("é", "a") == string_concat("ê", "a")',
            )
            self.assertNotEqual(wrong, SOURCE)
            _, bad = run(wrong, 3)
            self.assertEqual(bad["status"], "refuted")
            row = next(
                r
                for r in bad["analysis"]["functions"]
                if r["id"] == "concatproof.check"
            )
            witness = row["witness"]
            self.assertIn("Some(", witness["argument"])
            replay = witness["replay"]
            self.assertEqual(replay["mode"], "interpreter_trace")
            self.assertEqual(replay["function"], "concatproof.check")
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["domain_id"], "semaprax.contract.v1")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertTrue(replay["trace"])

            # The prefix is two UTF-8 bytes. Only the first bound guarantees
            # that the join fits the 16 MiB runtime limit for every input.
            run(SOURCE.replace("<= 64", "<= 16777214"), 0)
            _, oversized = run(SOURCE.replace("<= 64", "<= 16777215"), 4)
            self.assertEqual(oversized["status"], "incomplete")
            self.assertIn("unproved text length limit", oversized["analysis"]["reason"])

            # An arithmetic fault in an earlier operand precedes the final
            # comparison even on a path that would otherwise return true.
            checked = SOURCE.replace(
                "let joined =",
                "let n = string_len(text) + 9223372036854775807; let joined =",
            )
            _, overflow = run(checked, 3)
            failed = overflow["analysis"]["functions"][0]["witness"]["replay"]
            self.assertEqual(failed["phase"], "body")
            self.assertEqual(failed["status"]["domain_id"], "semaprax.arithmetic.v1")
            self.assertEqual(failed["status"]["code"], 1)

            # An owned payload cannot be consumed twice to form the result.
            invalid = SOURCE.replace(
                'string_concat("é", text)', "string_concat(text, text)"
            )
            self.assertNotEqual(invalid, SOURCE)
            source.write_text(invalid)
            refused = subprocess.run(
                [SPX, "check", str(source)], cwd=root, capture_output=True, timeout=30
            )
            self.assertEqual(refused.returncode, 1)
            self.assertIn(b"SPX-O101", refused.stderr)
            run(invalid, 2)


if __name__ == "__main__":
    unittest.main()
