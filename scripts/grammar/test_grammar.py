"""The grammar admits every committed source the parser admits (#3009)."""

import pathlib
import re
import subprocess
import unittest

import check
import derive
import gbnf_reader

ROOT = pathlib.Path(__file__).resolve().parents[2]
# Committed sources that the parser refuses.
INVALID = {
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-overflow-v1.spx",
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-success-v1.spx",
    "benchmarks/hot-reload-v1/fixtures/invalid/src/app.spx",
    "examples/native-law-project/src/LAWS.spx",
    "tests/project_owned_failure_fsm_v1/source.spx",
}


# Type names and callable forms, which the grammar reads as paths; `range` and
# `reversed` in a loop header, which it reads as calls; and `of`, which the
# parser looks for only to refuse it.
PATHS = {"FnMutI64", "FnOnce", "FnOnceI64", "FnOnceI64Pair", "bool", "i64", "of", "range", "reversed"}


def admitted():
    listed = subprocess.check_output(["git", "ls-files", "*.spx"], cwd=ROOT, text=True)
    return [str(ROOT / name) for name in listed.splitlines() if name not in INVALID]


class Grammar(unittest.TestCase):
    def test_gbnf_is_current(self):
        written = (check.HERE / "semaprax.gbnf").read_text()
        self.assertEqual(written, check.gbnf(check.rules()))

    def test_the_parser_has_no_keyword_the_grammar_lacks(self):
        words = set()
        for tree in check.rules().values():
            check.literals(tree, words)
        tables = derive.tables()
        self.assertEqual(set(tables["keywords"]) - words, PATHS)
        self.assertEqual(set(tables["punctuation"]) - words, set())
        source = derive.parser_sources() + "".join(
            path.read_text(encoding="utf-8") for path in (derive.SRC / "ast").rglob("*.rs")
        )
        named = set(re.findall(r'"(\w+)', source))
        self.assertEqual({w for w in words if w[0].isalpha()} - named, set())

    def test_gbnf_reads_and_admits_the_same_sources(self):
        productions = gbnf_reader.read((check.HERE / "semaprax.gbnf").read_text())
        empty, left = gbnf_reader.empty_and_left(productions)
        self.assertEqual(left, [])
        for path in admitted():
            text = pathlib.Path(path).read_text(encoding="utf-8")
            self.assertIsNone(gbnf_reader.recognize(productions, empty, text), path)

    def test_every_committed_source_is_admitted(self):
        self.assertEqual(check.main(admitted()), 0)


if __name__ == "__main__":
    unittest.main()
