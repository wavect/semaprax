"""Opt-in proof, wrong-order replay and three-engine check of Vec reversal."""

import copy
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = shutil.which("node")

sys.path.insert(0, str(HERE))
import review  # noqa: E402
import vector_reverse_law as law  # noqa: E402
from vector_reverse_shape import REVERSAL, Loop, inspect, instance_key  # noqa: E402

# Each result packs the length digit and then every element digit.
CALLS = """module demo.turn;

@id("demo.empty")
fn empty() -> i64
{
    let values: Vec<i64> = [];
    let turned = values.reverse();
    i64_from_usize(vec_len<i64>(turned))
}

@id("demo.one")
fn one() -> i64
{
    let values: Vec<i64> = [7];
    let turned = values.reverse();
    i64_from_usize(vec_len<i64>(turned)) * 10 + vec_get<i64>(turned, 0usize)
}

@id("demo.repeated")
fn repeated() -> i64
{
    let values: Vec<i64> = [2, 2, 3];
    let turned = values.reverse();
    let head = i64_from_usize(vec_len<i64>(turned)) * 10 + vec_get<i64>(turned, 0usize);
    head * 100 + vec_get<i64>(turned, 1usize) * 10 + vec_get<i64>(turned, 2usize)
}

@id("demo.four")
fn four() -> i64
{
    let values: Vec<i64> = [1, 2, 3, 4];
    let turned = values.reverse();
    let head = i64_from_usize(vec_len<i64>(turned)) * 10 + vec_get<i64>(turned, 0usize);
    let middle = vec_get<i64>(turned, 1usize) * 10 + vec_get<i64>(turned, 2usize);
    head * 1000 + middle * 10 + vec_get<i64>(turned, 3usize)
}

@id("demo.main")
fn main() -> i64
{
    empty() * 100000000000 + four() * 1000000 + repeated() * 100 + one()
}
"""
PROVIDED = "demo.turn.vec_reverse"
# Reversed ends, but the interior keeps its input order from length four on.
SKIPPED = (("low = low + 1usize;", "low = low + 2usize;"),)
# Both ends stay in place and only interior elements are swapped.
INTERIOR = (
    ("let mut low = 0usize;", "let mut low = 1usize;"),
    ("high = high - 1usize;", "high = high - 2usize;"),
)
OBLIGATIONS = {
    "empty",
    "init",
    "usize",
    "subtract",
    "index",
    "step",
    "decrease",
    "length",
    "reverse",
    "twice",
}


def expansion():
    """The very text that the parser brings in for `values.reverse()`."""
    text = (ROOT / "src/parser/text_spellings/lists.rs").read_text("utf-8")
    (found,) = re.findall(r'const REVERSE_SOURCE: &str = r#"(.*?)"#;', text, re.S)
    return found.replace("MODULE.vec_reverse", "user.order")


def edited(text, edits):
    for old, new in edits:
        if text.count(old) != 1:
            raise AssertionError(old)
        text = text.replace(old, new)
    return text


class Induction(unittest.TestCase):
    def test_only_the_reversal_closes_the_induction(self):
        rows = law.prove(REVERSAL)
        self.assertEqual({r["name"] for r in rows}, OBLIGATIONS)
        self.assertEqual({r["status"] for r in rows}, {"proved"}, rows)
        self.assertIsNone(law.find_witness(REVERSAL))
        for loop, name in ((Loop(0, 1, 2), "step"), (Loop(1, 2, 1), "init")):
            states = {r["name"]: r["status"] for r in law.prove(loop)}
            self.assertEqual(states[name], "failed", states)
            self.assertEqual(law.find_witness(loop), [1, 2, 3, 4])

    def test_solver_uncertainty_is_not_a_proof(self):
        with patch.object(law.z3.Solver, "check", return_value=law.z3.unknown):
            self.assertEqual({r["status"] for r in law.prove(REVERSAL)}, {"unknown"})


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, TMPDIR)),
    "absolute SPX and TMPDIR required",
)
class CheckedSource(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="vector-reverse-test-", dir=TMPDIR)
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.source = self.root / "turn.spx"

    def verify(self, text, template, code, *extra):
        self.source.write_text(text, "utf-8")
        out = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(HERE / "vector_reverse_law.py"),
                str(self.source),
                "--template",
                template,
                "--compiler",
                SPX,
                "--scratch",
                str(self.root),
                *map(str, extra),
            ],
            cwd=self.root,
            capture_output=True,
            timeout=300,
        )
        self.assertEqual(out.returncode, code, (out.stdout[-900:], out.stderr))
        if code == 2:
            self.assertEqual(out.stdout, b"")
            return None, None
        return out.stdout, json.loads(out.stdout)

    def test_method_expansion_and_receipt(self):
        raw, report = self.verify(CALLS, PROVIDED, 0)
        self.assertEqual(report["status"], "proved")
        self.assertEqual(report["loop"], REVERSAL._asdict())
        self.assertEqual(
            {s["caller"] for s in report["sites"]},
            {"demo.empty", "demo.one", "demo.repeated", "demo.four"},
        )
        self.assertEqual(
            [s["observed"] for s in report["samples"]],
            [[], [7], [3, 2, 2], [4, 3, 2, 1]],
        )
        receipt = self.root / "receipt.json"
        receipt.write_bytes(raw)
        self.assertEqual(self.verify(CALLS, PROVIDED, 0, "--replay", receipt)[0], raw)
        self.verify(
            CALLS.replace("[2, 2, 3]", "[2, 2, 5]"), PROVIDED, 2, "--replay", receipt
        )
        receipt.write_bytes(raw + b" ")
        self.verify(CALLS, PROVIDED, 2, "--replay", receipt)
        self.verify(CALLS, "demo.main", 2)

    def test_the_body_and_not_the_name_decides(self):
        # A user function takes over the method call, whatever its body does.
        own = '\n@id("user.order")\nfn vec_reverse<T>(values: own Vec<T>) -> Vec<T>\n'
        _, report = self.verify(CALLS + own + "{\n    values\n}\n", "user.order", 4)
        self.assertEqual(report["reason"], "unsupported vector swap loop")
        self.assertEqual(len(report["sites"]), 4)
        renamed = CALLS.replace("values.reverse()", "turn<i64>(values)")
        renamed += expansion().replace("fn vec_reverse<T>", "fn turn<T>")
        _, report = self.verify(renamed, "user.order", 0)
        self.assertEqual(report["status"], "proved")

    def test_wrong_orders_have_replayed_witnesses(self):
        for edits, observed, reversed_ends in (
            (SKIPPED, [4, 2, 3, 1], True),
            (INTERIOR, [1, 3, 2, 4], False),
        ):
            with self.subTest(edits=edits):
                text = CALLS + edited(expansion(), edits)
                _, report = self.verify(text, "user.order", 3)
                witness = report["witness"]
                self.assertEqual(witness["mode"], "interpreter_trace")
                self.assertEqual(witness["input"], [1, 2, 3, 4])
                self.assertEqual(witness["expected"], [4, 3, 2, 1])
                self.assertEqual(witness["observed"], observed)
                self.assertTrue(witness["length_preserved"])
                self.assertIs(witness["ends_reversed"], reversed_ends)
                self.assertIs(witness["ends_unchanged"], not reversed_ends)

    def test_altered_graph_shapes_are_refused(self):
        raw, _ = review.compile_snapshot(Path(SPX), CALLS.encode())
        key = instance_key(PROVIDED)
        (node,) = [n for n in review.decode(raw)["nodes"] if n.get("instance") == key]
        self.assertEqual(inspect(node, PROVIDED), REVERSAL)

        def condition(body):
            body["statements"][3]["condition"]["op"] = "<="

        def same_index(body):
            steps = body["statements"][3]["body"]["statements"]
            steps[2]["value"]["args"][1] = steps[1]["value"]["args"][1]

        def callee(body):
            steps = body["statements"][3]["body"]["statements"]
            steps[3]["value"]["callee"] = "user.set"

        def no_swap(body):
            steps = body["statements"][3]["body"]["statements"]
            steps[3]["value"]["args"][2] = steps[4]["value"]["args"][2]

        for change in (condition, same_index, callee, no_swap):
            altered = copy.deepcopy(node)
            change(altered["body"])
            with self.subTest(change=change.__name__), self.assertRaises(ValueError):
                inspect(altered, PROVIDED)

    @unittest.skipUnless(NODE, "node required for Core Wasm")
    def test_interpreter_native_and_core_wasm_agree(self):
        def run(*command):
            out = subprocess.run(
                [str(c) for c in command],
                cwd=self.root,
                capture_output=True,
                timeout=300,
            )
            self.assertEqual(out.returncode, 0, (out.stdout[-900:], out.stderr))
            return out.stdout.decode().strip()

        for name, text, expected in (
            ("provided", CALLS, "44321332217"),
            ("skipped", CALLS + edited(expansion(), SKIPPED), "44231332217"),
            ("interior", CALLS + edited(expansion(), INTERIOR), "41324322317"),
        ):
            with self.subTest(name=name):
                self.source.write_text(text, "utf-8")
                self.assertEqual(run(SPX, "run", self.source), expected)
                binary, web = self.root / f"{name}-native", self.root / f"{name}-web"
                run(SPX, "build", self.source, "--target", "native", "-o", binary)
                self.assertEqual(run(binary), expected)
                run(SPX, "build", self.source, "--target", "web", "-o", web)
                runner = ROOT / "scripts/verify-web.mjs"
                self.assertEqual(run(NODE, runner, web, expected), expected)


if __name__ == "__main__":
    unittest.main()
