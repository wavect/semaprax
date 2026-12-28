"""The two grammar projections and the compiler on cast targets (#3103)."""

import os
from pathlib import Path
import tempfile
import unittest

import check
import derive
import gbnf_reader
import verdict


# The first function of the completed seed 3011, including its line break.
SEED_3011 = """fn larger(a: i64, b: i64) -> i64
{
    a > b ? as b ::
    a
}
"""

VALID = (
    "fn main() -> i64 { 2 as u8 as i64 }",
    "fn main() -> i64 { (65 as char) as int }",
    "fn main() -> i64 { -2 as f64 as i64 }",
)
INVALID = (
    SEED_3011,
    "fn main() -> i64 { 1 as b }",
    "fn main() -> i64 { 1 as string }",
    "fn main() -> i64 { 1 as Vec<i64> }",
)


class Casts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        rules = check.rules()
        cls.productions = check.plain(rules)
        cls.words = set()
        for rule in rules.values():
            check.literals(rule, cls.words)
        cls.gbnf = gbnf_reader.read(check.gbnf(rules))
        cls.empty, _ = gbnf_reader.empty_and_left(cls.gbnf)

    def reads(self, source, expected):
        stream, bad = check.tokens(source, self.words)
        self.assertIsNone(bad, source)
        self.assertEqual(check.recognize(self.productions, stream) is None, expected, source)
        self.assertEqual(gbnf_reader.recognize(self.gbnf, self.empty, source) is None, expected, source)

    def test_targets_and_chains(self):
        for target in derive.cast_targets():
            self.reads(f"fn cast(x: {target}) -> {target} {{ x as {target} }}", True)
        for text in VALID:
            self.reads(text, True)
        for text in INVALID:
            self.reads(text, False)

    def test_only_a_grouped_cast_can_take_a_postfix(self):
        for suffix in ("?", ".field", "::Case", "[0]", "(0)"):
            self.reads("fn f() -> i64 { 1 as i64" + suffix + " }", False)
        self.reads("fn f() -> i64 { (1 as i64).to_string() }", True)

    @unittest.skipUnless(os.environ.get("SEMAPRAX_GRAMMAR_COMPILER"), "needs a compiler")
    def test_compiler_agrees_on_cast_spellings(self):
        compiler = os.environ["SEMAPRAX_GRAMMAR_COMPILER"]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory).resolve() / "cast.spx"
            for text in VALID + INVALID:
                with self.subTest(source=text):
                    path.write_text(text + "\n", encoding="utf-8")
                    code = verdict.refusal(compiler, ["fmt", str(path), "--check", "--json"])
                    self.assertEqual(code, None if text in VALID else "SPX-P106")
