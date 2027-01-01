"""Opt-in element-local text proofs beyond the enumerated list lengths."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
PY = sys.executable
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module example.words;
@id("example.check") fn check(names: borrow Vec<string>) -> bool
    REQUIRES
    ensures PREDICATE
{ true }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""
PACKAGES = 'requires forall word in names: str_starts_with(word, str"pkg-")'
SAFE = 'forall word in names: !str_contains(word, str"..")'


def spell(predicate, requires=""):
    return SOURCE.replace("REQUIRES", requires).replace("PREDICATE", predicate)


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class TextListElements(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="text-elements-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()

    def verify(self, code, predicate, requires="", *extra):
        source = self.root / "words.spx"
        source.write_text(spell(predicate, requires), encoding="utf-8")
        out = subprocess.run(
            [SPX, "verify", "--contracts", str(source), "--solver", PY]
            + ["--scratch", str(self.root), "--full", *map(str, extra)],
            cwd=self.root,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
        return out.stdout, json.loads(out.stdout) if code != 2 else None

    def target(self, report):
        rows = report["analysis"]["functions"]
        return next(r for r in rows if r["id"] == "example.check")

    def witness(self, report):
        last = self.target(report)["obligations"][-1]
        self.assertEqual(last["status"], "refuted")
        self.assertEqual(last["replay"]["mode"], "interpreter_trace")
        return last["replay"]

    def test_proof_without_a_length_guard(self):
        self.verify(0, 'forall word in names: word == "x" || word != "x"')
        given = PACKAGES + ' && !str_contains(word, str".")'
        raw, good = self.verify(0, SAFE, given)
        scope = good["analysis"]["scope"]
        self.assertEqual(scope["method"], "element_local_induction")
        self.assertEqual(scope["max_length"], 1_048_576)
        self.assertEqual(scope["proof"]["cross_element"], "unsupported")
        self.assertFalse(good["runtime_limits_proved"])
        self.assertEqual(
            [
                (o["phase"], o["empty"], o["step"])
                for o in self.target(good)["obligations"]
            ],
            [
                ("requires", "no_iteration", "proved"),
                ("ensures", "no_iteration", "proved"),
            ],
        )
        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw)
        self.assertEqual(self.verify(0, SAFE, given, "--replay", receipt)[0], raw)
        self.verify(2, SAFE, PACKAGES, "--replay", receipt)
        # The admitted lengths exceed anything a replay could build.
        self.verify(0, SAFE, "requires names.len() > 1000usize\n    " + given)
        self.verify(0, "result && names.len() >= 9usize", "requires names.len() > 8usize")

    def test_refutation_beyond_eight_elements(self):
        raw, bad = self.verify(
            3, SAFE, "requires names.len() > 8usize\n    " + PACKAGES
        )
        hit = self.witness(bad)
        (words,) = hit["args"]
        self.assertEqual(len(words), 9)
        self.assertTrue(all(w.startswith("pkg-") for w in words))
        self.assertEqual([".." in w for w in words], [False] * 8 + [True])
        self.assertEqual(hit["failure"]["index"], 8)
        self.assertEqual(hit["failure"]["phase"], "ensures")
        self.assertTrue(hit["clause"])
        self.assertEqual(hit["status"]["domain_id"], "semaprax.contract.v1")
        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw.replace(words[-1].encode(), b"pkg-other"))
        self.verify(
            2,
            SAFE,
            "requires names.len() > 8usize\n    " + PACKAGES,
            "--replay",
            receipt,
        )
        # No word passes, so the first element fails at every length.
        _, never = self.verify(3, "forall word in names: word != word")
        self.assertEqual(self.witness(never)["failure"]["index"], 0)
        _, empty = self.verify(3, "names.len() > 0usize")
        self.assertEqual(self.witness(empty)["args"], [[]])

    def test_later_fault_and_short_circuit(self):
        fault = (
            'forall word in names: word == "ok"'
            ' || vec_str_at(names, names.len()) == "x"'
        )
        nine = "requires names.len() >= 9usize"
        _, bad = self.verify(3, fault, nine)
        hit = self.witness(bad)
        (words,) = hit["args"]
        self.assertEqual(words[:-1], ["ok"] * 8)
        self.assertNotEqual(words[-1], "ok")
        self.assertEqual(hit["failure"]["index"], 8)
        self.assertEqual(hit["status"]["domain_id"], "semaprax.vec.v1")
        # The left operand always decides, so the bad read never runs.
        self.verify(0, fault, nine + '\n    requires forall word in names: word == "ok"')
        # A faulting requirement is a failure, not an excluded input.
        _, early = self.verify(3, "result", "requires " + fault)
        self.assertEqual(self.witness(early)["failure"]["phase"], "requires")

    def test_incomplete_outside_the_fragment(self):
        each = "forall i: usize in 0usize..names.len(): "
        local = "unsupported element-local text policy"
        for predicate, requires, reason in (
            (each + "vec_str_at(names, i) == vec_str_at(names, 0usize)", "", local),
            (each + 'vec_str_at(names, i + 1usize) == "x"', "", local),
            (each + 'i == 0usize || vec_str_at(names, i) == "x"', "", local),
            (
                "forall i: usize in 1usize..names.len(): "
                'vec_str_at(names, i) == "x"',
                "",
                local,
            ),
            ('exists word in names: word == "x"', "", local),
            # Unsupported syntax stays incomplete after an earlier refutation.
            (
                'forall word in names: word == "x"\n'
                '    ensures exists word in names: word == "x"',
                "",
                local,
            ),
            (
                SAFE,
                "requires names.len() > 24usize",
                "unsupported text list replay budget",
            ),
            (SAFE, "requires names.len() > 1048576usize", "empty_domain"),
            (
                SAFE,
                'requires forall word in names: word == "a" && word == "b"',
                "empty_element_domain",
            ),
            # No element can exist, so the exact length is vacuous as well.
            (
                "names.len() == 0usize",
                'requires forall word in names: word == "a" && word == "b"',
                "empty_element_domain",
            ),
            ("result", "requires names.len() == 0usize", "empty_element_domain"),
        ):
            with self.subTest(predicate=predicate, requires=requires):
                _, report = self.verify(4, predicate, requires)
                self.assertEqual(report["analysis"]["reason"], reason)

    def test_unknown_solver_and_changed_helper(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import review
        import text_list_elements as subject

        data = spell("forall word in names: word == word").encode()
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)

        def check(wire):
            return compiler_verify.check(compiler, data, wire, binary, None)

        self.assertEqual(check(raw)["status"], "proved")
        with patch.object(subject, "solve", return_value=(subject.z3.unknown, None)):
            self.assertEqual(check(raw)["reason"], "solver_unknown")

        def loop(graph):
            return next(n for n in graph["nodes"] if n.get("name") == "forall_1")

        # A skipped first element, a longer stride and a lost increment each
        # break the induction even though the predicate is unchanged.
        graph = review.decode(raw)
        check_node = next(n for n in graph["nodes"] if n["id"] == "example.check")
        check_node["ensures_graph"][0]["args"][0]["value"] = "1"
        self.assertEqual(check(review.encode(graph))["status"], "incomplete")
        graph = review.decode(raw)
        step = loop(graph)["body"]["statements"][1]["body"]["statements"][1]
        step["value"]["right"]["value"] = "2"
        self.assertEqual(check(review.encode(graph))["status"], "incomplete")
        graph = review.decode(raw)
        loop(graph)["body"]["statements"][1]["body"]["statements"].pop()
        self.assertEqual(check(review.encode(graph))["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
