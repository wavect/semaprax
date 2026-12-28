"""Both grammar projections must read the source and shorthand corpus (#3009).

Set SEMAPRAX_GRAMMAR_COMPILER to a built compiler to recheck the four
intentional parse failures against the actual parser.
"""

import ast
import hashlib
import io
import itertools
import os
import pathlib
import re
import subprocess
import tempfile
import unittest
from unittest import mock

import check
import decode
import derive
import gbnf_reader

ROOT = pathlib.Path(__file__).resolve().parents[2]
# The overflow expression is well formed. Its failure is a runtime decision.
CHECKED_U32 = {
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-boundary-v2.spx":
        "4425fc6dbe957712ee578c5dcee6a8f0fb3dd8d7962c5d67302c0158b238396d",
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-overflow-v1.spx":
        "513e6e823f2a3f41dfd531a5f22741978a00ce35a483c8c1e8bf46104f83d427",
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-success-v1.spx":
        "348dbde02c2f1956f982700ee0af57af577800800d2157230de1f4556f840a38",
}

# An incomplete call and a template with holes. Review any fixture change.
INVALID = {
    "benchmarks/hot-reload-v1/fixtures/invalid/src/app.spx":
        "75baec7fbdcdbede32ad5620d2a1aeb85e36a5239a87c246ece9d4ce008d2917",
    "tests/project_owned_failure_fsm_v1/source.spx":
        "f7948c9701be46cc834dd801efa83203e7906c29d23d6a155c9f58e627691da3",
}

# Callable forms read as paths, loop-header calls, and a refused keyword.
PATHS = {"FnMutI64", "FnOnce", "FnOnceI64", "FnOnceI64Pair", "of", "range", "reversed"}


def fixture(path, name):
    """Read the raw or line-continued literal used by the Rust test itself."""
    text = (ROOT / "tests" / path).read_text(encoding="utf-8")
    value = text.split(f"const {name}: &str = ", 1)[1]
    if value.startswith('r#"'):
        return value[3:].split('"#;', 1)[0]
    literal = re.match(r'"(?:[^"\\]|\\.)*";', value, re.S)[0]
    return ast.literal_eval(re.sub(r"\\\n\s*", "", literal[:-1]))


def spellings():
    """Use the same module context and escaped cells as documentation/source_spellings.rs."""
    head, locals_ = (fixture("documentation/source_spellings.rs", n) for n in ("HEAD", "LOCALS"))
    section = None
    page = (ROOT / "docs/SOURCE-SPELLINGS-V1.md").read_text(encoding="utf-8")
    for number, line in enumerate(page.splitlines(), 1):
        if line.startswith("## "):
            section = line[3:]
        if not line.startswith("| `") or line.startswith("| `fmt`"):
            continue
        written = re.split(r"(?<!\\)\|", line)[1].strip().strip("`").replace("\\|", "|")
        if section == "A whole file":
            source = written
        else:
            body = section == "In a function body"
            source = (
                head + ("" if body else written)
                + '\n@id("app.main")\nfn main() -> i64\n    uses { process.stdout.write }\n{'
                + locals_ + "    " + (written if body else "") + "\n    0\n}\n"
            )
        yield f"SOURCE-SPELLINGS-V1.md:{number}", source


class Decoding(unittest.TestCase):
    def test_select_one_pair_and_report_timeouts(self):
        timeout = subprocess.TimeoutExpired("llama", decode.SECONDS)
        with tempfile.TemporaryDirectory() as keep, mock.patch(
            "subprocess.run", side_effect=timeout
        ) as run, mock.patch("sys.stdout", new_callable=io.StringIO) as log:
            model = pathlib.Path(keep) / "model"
            model.write_bytes(b"fixture")
            decode.cli(["spx", "llama", str(model), keep, "--task-index", "2"])
            self.assertEqual(run.call_count, 2)
            for constrained, call in enumerate(run.call_args_list):
                args = call.args[0]
                self.assertEqual(args[args.index("-s") + 1], "3011")
                self.assertEqual(args[args.index("-p") + 1], decode.prompt(decode.TASKS[2]))
                self.assertEqual(args[args.index("-n") + 1], "120")
                self.assertEqual("--grammar-file" in args, bool(constrained))
                self.assertEqual(call.kwargs["timeout"], 150)
            self.assertEqual(log.getvalue().count("seed=3011 elapsed_seconds="), 2)
            self.assertEqual(log.getvalue().count("timeout=True closed=False"), 2)


class Spacing(unittest.TestCase):
    def test_nested_value_before_punctuation_has_one_continuation(self):
        def lit(text):
            return ("lit", text)

        rules, start = check.spaced({
            "program": [["value", lit(";")]],
            "value": [[lit("x")], [lit("("), "value", lit(")")]],
        })
        self.assertNotIn("|", rules[start])
        self.assertEqual(len([name for name in rules if name.startswith("value-")]), 1)
        self.assertEqual(check.factored([("x",), ("x", "y"), ("x", "z")]), 'x ("" | y | z)')

    def test_nullable_separators_and_whitespace(self):
        # A nullable suffix passes on the previous word boundary. A
        # punctuation token, including one in a recursive call, resets it.
        grammar = {
            "program": ("alt", [("seq", [("ref", "value"), ("opt", ("lit", ";")),
                                          ("opt", ("lit", "y")), ("lit", "z")])]),
            "value": ("alt", [("seq", [("lit", "x")]),
                              ("seq", [("lit", "("), ("ref", "value"), ("lit", ")")])]),
        }
        rules = gbnf_reader.read(check.gbnf(grammar))
        empty, left = gbnf_reader.empty_and_left(rules)
        self.assertEqual(left, [])
        for parts in itertools.product(
            ("x", "(x)", "((x))"), ("", ";"), ("", " ", "// gap\n"), ("", "y"), ("", " ")
        ):
            source = "".join(parts) + "z"
            offset = gbnf_reader.recognize(rules, empty, source)
            self.assertEqual(offset is None, not re.search("[xyz]{2}", source), source)


class Grammar(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rules = check.rules()
        cls.productions = check.plain(cls.rules)
        cls.words = set()
        for tree in cls.rules.values():
            check.literals(tree, cls.words)
        cls.written = (check.HERE / "semaprax.gbnf").read_text(encoding="utf-8")
        cls.gbnf = gbnf_reader.read(cls.written)
        cls.empty, cls.left = gbnf_reader.empty_and_left(cls.gbnf)

    def test_all_references_resolve_but_only_nullable_prefixes_form_left_edges(self):
        for text in ('root ::= "x" missing', 'root ::= "x" | "y" missing',
                     'root ::= "x"\nunused ::= [ab] missing'):
            with self.subTest(text=text), self.assertRaisesRegex(ValueError, "undefined rule `missing`"):
                gbnf_reader.empty_and_left(gbnf_reader.read(text))
        for text, expected in [('root ::= "x" root | ""', []),
                               ('root ::= "x"? root | "y"', ["root"])]:
            _, left = gbnf_reader.empty_and_left(gbnf_reader.read(text))
            self.assertEqual(left, expected)

    def test_gbnf_is_current(self):
        self.assertEqual(self.left, [])
        self.assertEqual(self.written, check.gbnf(self.rules))

    def test_the_parser_has_no_keyword_the_grammar_lacks(self):
        tables = derive.tables()
        self.assertEqual(set(tables["keywords"]) - self.words, PATHS)
        self.assertEqual(set(tables["punctuation"]) - self.words, set())
        source = derive.parser_sources() + derive.read("native_law_source.rs") + "".join(
            path.read_text(encoding="utf-8") for path in (derive.SRC / "ast").rglob("*.rs")
        )
        named = set(re.findall(r'"(\w+)', source))
        self.assertEqual({w for w in self.words if w[0].isalpha()} - named, set())

    def assert_reads(self, source, valid=True):
        stream, bad = check.tokens(source, self.words)
        if stream is not None:
            stop = check.recognize(self.productions, stream)
            if stop is not None:
                bad = stream[stop][2] if stop < len(stream) else len(source)
        offset = gbnf_reader.recognize(self.gbnf, self.empty, source)
        for reader, position in (("EBNF", bad), ("GBNF", offset)):
            with self.subTest(reader=reader):
                if valid:
                    self.assertIsNone(position, source[max(0, (position or 0) - 30):(position or 0) + 35])
                else:
                    self.assertIsNotNone(position, source[:100])

    def test_every_committed_source_is_admitted(self):
        listed = subprocess.check_output(["git", "ls-files", "-z", "*.spx"], cwd=ROOT)
        names = listed.decode().rstrip("\0").split("\0")
        self.assertTrue((INVALID.keys() | CHECKED_U32.keys()) <= set(names))
        for name in names:
            with self.subTest(path=name):
                path = ROOT / name
                source = path.read_text(encoding="utf-8")
                if name in INVALID:
                    self.assertEqual(hashlib.sha256(source.encode()).hexdigest(), INVALID[name])
                    compiler = os.environ.get("SEMAPRAX_GRAMMAR_COMPILER")
                    if compiler:
                        result = subprocess.run(
                            [compiler, "fmt", str(path), "--check", "--json"],
                            capture_output=True, text=True, timeout=60,
                        )
                        self.assertGreater(result.returncode, 0)
                        self.assertRegex(result.stdout + result.stderr, r'"code":\s*"SPX-P\d+"')
                self.assert_reads(source, name not in INVALID)

    def test_checked_u32_fixtures(self):
        from verdict import refusal

        compiler = os.environ.get("SEMAPRAX_GRAMMAR_COMPILER")
        for name, digest in CHECKED_U32.items():
            with self.subTest(path=name):
                path = ROOT / name
                raw = path.read_bytes()
                self.assertEqual(hashlib.sha256(raw).hexdigest(), digest)
                self.assert_reads(raw.decode("utf-8"))
                if compiler:
                    self.assertIsNone(refusal(compiler, ["fmt", str(path), "--check", "--json"]))

    def test_map_literals(self):
        self.assert_reads("fn empty() -> Map<string, i64> { {} }")
        self.assert_reads('fn main() -> i64 { let ages = {"ann": 4, "bob": 5}; ages["ann"] }')
        self.assert_reads("fn main() -> i64 { let m = {-1: 2, 0: 3,}; m[0] }")
        self.assert_reads("fn main() -> i64 { let m = {1: }; 0 }", valid=False)
        self.assert_reads("fn main() -> i64 {}", valid=False)

    def test_map_first_key_selects_the_literal(self):
        self.assert_reads("fn main() -> i64 { let m = {1: 2, 1 + 1: 3}; m[2] }")
        self.assert_reads("fn f(k: i64) -> i64 { let m = {-k: 1, (k + 2): 3,}; m[0] }")
        for entries in ("1 + 1: 3", "1: 2, 3 + : 4", "1: 2, 3:"):
            self.assert_reads("fn main() -> i64 { let m = {" + entries + "}; 0 }", False)

    def test_refinement_boundaries(self):
        head = "type Positive = i64 where self > 0"
        self.assert_reads(head)
        self.assert_reads(head + "\nfn main() -> i64 { 1 }")
        self.assert_reads(head + '\n@id("app.main") fn main() -> i64 { 1 }')
        self.assert_reads("type Positive = i64 where", False)

    def test_lexer_whitespace(self):
        for space in ("\v", "\f", "\u0085", "\u00a0", "\u1680", "\u2000", "\u200a",
                      "\u2028", "\u2029", "\u202f", "\u205f", "\u3000"):
            self.assert_reads(f"fn{space}main(){space}{{}}")
        for other in ("\u001c", "\u200b", "\ufeff"):
            self.assert_reads(f"fn{other}main() {{}}", False)

    def test_map_writeback(self):
        for name in ("WRITEBACK", "MEMO"):
            self.assert_reads(fixture("language/printing_web/given_back.rs", name))
        self.assert_reads("fn update(mut m: Map<i64, i64>) { m[1] = 3; }")
        self.assert_reads("fn update(m: mut Map<i64, i64>) { m[1] = 3; }")

    def test_documented_spellings(self):
        rows = list(spellings())
        self.assertGreaterEqual(len(rows), 85)
        for label, source in rows:
            with self.subTest(row=label):
                self.assert_reads(source)

    def test_decode_counts_only_a_closed_main(self):
        partial = 'fn main() { if true { println("}"); } // }\n'
        self.assertIsNone(decode.main_end(partial))
        self.assertEqual(decode.main_end(partial + "}\nfn extra() {}"), len(partial) + 1)
        line = "fn main() -> i64 { 3 }"
        self.assertEqual(decode.main_end(line), len(line))

    def test_contract_syntax(self):
        for file, name in (("loop_invariants", "QUANTIFIED"), ("refinements", "SOURCE"),
                           ("protocol_bounds", "AREAS")):
            with self.subTest(fixture=file):
                self.assert_reads(fixture(f"language/printing_web/{file}.rs", name))
        self.assert_reads("fn finite() -> f64 { 1e-21 } // no final newline")
        self.assert_reads("fn ok(n: i64) -> bool { forall i: i64 in 0..=n => i <= n }")
        for broken in (
            "type Positive = i64 where ;",
            "fn ok(n: i64) -> bool { forall i in 0..n: }",
            "fn f<T: >(x: T) -> T { x }",
            "fn finite() -> f64 { 1e- }",
        ):
            with self.subTest(broken=broken):
                self.assert_reads(broken, False)


if __name__ == "__main__":
    unittest.main()
