"""Opt-in record string containment proof and concrete counterexample replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = """module containment;
@id("containment.doc") record Doc { @id("containment.text") text: string, }
@id("containment.check") fn check(d: own Doc)->bool
    ensures result == true
{
    match own d {
        Doc { text } => string_contains(text, "")
            && (!string_contains(text, "éa") || string_contains(text, "a"))
            && (!string_contains(text, "aba") || string_contains(text, "ba"))
            && (!string_starts_with(text, "aba") || string_contains(text, "ab")),
    }
}
@id("app.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and local z3-solver required",
)
class RecordLiterals(unittest.TestCase):
    def test_utf8_domain_and_byte_roundtrip(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import record_utf8
        import z3

        domain = record_utf8.valid_utf8()
        for text in (
            "",
            "\0",
            "\x7f\x80",
            "é",
            "€",
            "🙂",
            "\ud7ff\ue000",
            "\U0010ffff",
            r"\u{0}",
        ):
            value = record_utf8.encode(text)
            self.assertTrue(z3.is_true(z3.simplify(z3.InRe(value, domain))), repr(text))
            self.assertEqual(record_utf8.decode(value, 256), text)
        for raw in (
            b"\x80",
            b"\xc0\x80",
            b"\xe0\x80\x80",
            b"\xed\xa0\x80",
            b"\xf0\x80\x80\x80",
            b"\xf4\x90\x80\x80",
            b"\xe2\x82",
        ):
            value = z3.StringVal("".join(chr(256 + byte) for byte in raw))
            self.assertTrue(z3.is_false(z3.simplify(z3.InRe(value, domain))), raw)
            self.assertIsNone(record_utf8.decode(value, 256))

    def test_literal_contains_overlap_and_replayed_failure(self):
        with tempfile.TemporaryDirectory(prefix="record-contains-") as work:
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
                if r["id"] == "containment.check"
            )
            self.assertEqual(row["status"], "proved")
            receipt.write_bytes(raw)
            replay, _ = run(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            run(SOURCE + "\n", 2, "--replay", receipt)

            wrong = SOURCE.replace(
                'string_contains(text, "a")', 'string_contains(text, "b")'
            )
            self.assertNotEqual(wrong, SOURCE)
            _, bad = run(wrong, 3)
            self.assertEqual(bad["status"], "refuted")
            row = next(
                r
                for r in bad["analysis"]["functions"]
                if r["id"] == "containment.check"
            )
            self.assertEqual(row["status"], "refuted")
            witness = row["witness"]
            self.assertIn("éa", witness["argument"])
            replay = witness["replay"]
            self.assertEqual(replay["mode"], "interpreter_trace")
            self.assertEqual(replay["function"], "containment.check")
            self.assertEqual(replay["phase"], "ensures")
            self.assertEqual(replay["status"]["domain_id"], "semaprax.contract.v1")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertTrue(replay["trace"])

            def example(predicate):
                start = SOURCE.index("=> ") + 3
                end = SOURCE.index(",\n    }", start)
                return SOURCE[:start] + predicate + SOURCE[end:]

            suffix = 'string_ends_with(string_as_str(text), str".csv")'
            rule = example(
                f'if {suffix} {{ string_contains(text, ".csv") }} else {{ true }}'
            )
            _, checked = run(rule, 0)
            item = checked["analysis"]["functions"][0]
            self.assertEqual(item["expanded"], ["containment.string_ends_with"])
            self.assertEqual(item["text_model"], "utf8_bytes")
            _, bad = run(
                rule.replace(
                    'string_contains(text, ".csv")', 'string_contains(text, ".jpg")'
                ),
                3,
            )
            hit = bad["analysis"]["functions"][0]["witness"]
            self.assertIn('.csv"', hit["argument"])
            self.assertEqual(hit["replay"]["phase"], "ensures")

            # Byte length forces the prefix and suffix to share one byte.
            overlap = example(
                'if string_len(text) == 3 && string_starts_with(text, "ab") && string_ends_with(string_as_str(text), str"ba") { text == "aba" } else { true }'
            )
            run(overlap, 0)
            run(example('string_ends_with(string_as_str(text), str"")'), 0)
            _, nul = run(
                example(
                    r'if string_len(text) == 1 && string_contains(text, "\u{0}") { false } else { true }'
                ),
                3,
            )
            self.assertEqual(
                nul["analysis"]["functions"][0]["witness"]["argument"],
                r'Doc { text: "\u{0}" }',
            )
            _, unsupported = run(example("string_contains(text, text)"), 4)
            self.assertEqual(unsupported["status"], "incomplete")

            # Same signature and ID with a different implementation.
            altered = (
                rule
                + """
@id("containment.string_ends_with")
fn string_ends_with(text: borrow str, suffix: borrow str) -> bool
{
    let whole = string_from_str(text);
    let end = string_from_str(suffix);
    let from = string_len(whole) - string_len(end);
    from >= 0 && string_find(whole, end, from) != from
}
"""
            )
            _, refused = run(altered, 4)
            self.assertEqual(refused["status"], "incomplete")

            sys.path.insert(0, str(HERE))
            self.addCleanup(sys.path.pop, 0)
            from unittest.mock import patch
            import compiler_verify
            import review
            import z3

            compiler = Path(SPX)
            raw, binary = review.compile_snapshot(compiler, rule.encode())
            with patch.object(z3.Solver, "check", return_value=z3.unknown):
                result = compiler_verify.check(
                    compiler, rule.encode(), raw, binary, None
                )
            self.assertEqual(result["status"], "incomplete")
            self.assertEqual(result["functions"][0]["reason"], "solver_unknown")


if __name__ == "__main__":
    unittest.main()
