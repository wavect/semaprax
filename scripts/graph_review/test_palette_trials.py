"""Palette tests over generated schedules and live scalar interpreter trials."""

import importlib.util
from itertools import combinations
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

Z3 = importlib.util.find_spec("z3") is not None
SPX = os.environ.get("SPX")
if Z3:
    import z3
    import palette_trials as palette

VALUES = [0, 1, -1, 2, -2, 10, -10, 100, -100]


@unittest.skipUnless(Z3, "requires z3")
class Planning(unittest.TestCase):
    def test_domain_and_input_validation(self):
        for bad in (
            [],
            [True],
            [False, 1],
            [1, 1],
            ["1"],
            [0.0],
            list(range(10)),
            [1 << 63],
            [-(1 << 63) - 1],
        ):
            with self.assertRaisesRegex(ValueError, "palette"):
                palette.validate(bad)
        self.assertEqual(palette.validate(VALUES), VALUES)
        for token in ("-0", "012", "+1", "1_2", "١٢", str(1 << 63)):
            with self.assertRaises(ValueError):
                palette.integer(token)
        self.assertEqual(palette.integer("-9223372036854775808"), -(1 << 63))
        for args in ([], [z3.Bool("x")], z3.BitVecs("a b c d e", 64)):
            with self.assertRaisesRegex(ValueError, "i64"):
                palette.plan(SimpleNamespace(args=args, pre=[]), VALUES)

    def test_diversity_and_explicit_gaps(self):
        args = z3.BitVecs("a b c d", 64)
        for correlation, expected in ((False, 96), (True, 89)):
            pre = [(args[0] == args[1], z3.BoolVal(True))] if correlation else []
            terms = SimpleNamespace(args=args, pre=pre)
            with patch.object(z3, "Solver", side_effect=AssertionError):
                p = palette.plan(terms, VALUES)
            self.assertEqual(p, palette.plan(terms, VALUES))
            self.assertLessEqual(p["candidates"], 625)
            samples = [tuple(map(int, row)) for row in p["samples"]]
            self.assertEqual(len(samples), 16)
            self.assertEqual(len(set(samples)), 16)
            self.assertTrue(
                all(set(v) == set(VALUES) for v in zip(*samples, strict=True))
            )
            if correlation:
                self.assertTrue(all(s[0] == s[1] for s in samples))
            pairs = [
                (i, j, x, y)
                for i, j in combinations(range(4), 2)
                for x in VALUES
                for y in VALUES
            ]
            gaps = [
                k
                for k, (i, j, x, y) in enumerate(pairs)
                if not any((s[i], s[j]) == (x, y) for s in samples)
            ]
            coverage = palette.coverage(4, VALUES, p["samples"])
            self.assertEqual(coverage["single_hits"], 36)
            self.assertEqual(coverage["pair_hits"], expected)
            self.assertEqual(coverage["pair_gaps"], gaps)
            self.assertEqual(coverage["pairs"], 486)

    def test_no_samples_unsafe_or_interior(self):
        x = z3.BitVec("x", 64)
        for pre in ([(x == 7, z3.BoolVal(True))], [(x == 0, x != 0)]):
            p = palette.plan(SimpleNamespace(args=[x], pre=pre), VALUES)
            self.assertEqual((p["samples"], p["valid"]), ([], 0))
            c = palette.coverage(1, VALUES, [])
            self.assertEqual(c["single_gaps"], list(range(9)))
            self.assertEqual(c["pair_gaps"], [])

    def test_widths_and_tiny_palettes(self):
        for width in range(1, 5):
            for size in range(1, 10):
                values = VALUES[:size]
                rows = palette.vectors(width, values)
                self.assertLessEqual(len(rows), 625)
                self.assertEqual(len(set(rows)), len(rows))
                self.assertTrue(
                    all(len(v) == width and set(v) <= set(values) for v in rows)
                )
                self.assertTrue(all(tuple([v] * width) in rows for v in values))
        p = palette.plan(SimpleNamespace(args=[z3.BitVec("x", 64)], pre=[]), [1])
        self.assertEqual(p["samples"], [["1"]])

    def test_stale_and_limits(self):
        doc = {"status": "incomplete"}
        raw = palette.review.encode(doc)
        self.assertEqual(palette.render(doc, len(raw), raw), raw)
        for limit, prior in ((len(raw) - 1, raw), (len(raw), raw + b" "), (0, None)):
            with self.assertRaises(ValueError):
                palette.render(doc, limit, prior)

    def test_drift_during_execution(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source = root / "probe.spx"
            source.write_bytes(b"before")
            compiler = root / "tool"
            compiler.write_bytes(b"compiler")
            node = dict(persistent=True, id="p.f")
            terms = SimpleNamespace(args=[z3.BitVec("x", 64)], pre=[])

            def change(*args):
                source.write_bytes(b"after")
                return dict(outcome=dict(kind="returned"), interpreter="some")

            info = dict(
                compiler=palette.regression.file_digest(compiler),
                revision="r",
                source=palette.review.digest(b"before"),
                graph="g",
            )
            with (
                patch.object(palette, "tool_ids", return_value={}),
                patch.object(
                    palette.prove_body, "snapshot", return_value=(info, {"p.f": node})
                ),
                patch.object(palette.body_terms, "lower", return_value=terms),
                patch.object(palette.regression, "evaluate", side_effect=change),
                self.assertRaisesRegex(ValueError, "drift"),
            ):
                palette.generate(compiler, source, root, "p.f", [1])


@unittest.skipUnless(SPX and Path(SPX).is_absolute() and Z3, "requires SPX and z3")
class LivePalette(unittest.TestCase):
    def test_interpreter_and_exact_replay(self):
        text = """module demo;
@id("demo.f") fn f(x: i64) -> i64 requires x != 0 ensures result == x { x }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(text)

            def run(*extra):
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        palette.__file__,
                        "--compiler",
                        SPX,
                        "--source",
                        source,
                        "--scratch",
                        root,
                        "--target",
                        "demo.f",
                        "--value",
                        "0",
                        "--value",
                        "-10",
                        *extra,
                    ],
                    capture_output=True,
                    timeout=90,
                )

            first = run()
            self.assertEqual(first.returncode, 4, first.stderr)
            doc = json.loads(first.stdout)
            self.assertEqual(doc["coverage"]["single_gaps"], [0])
            self.assertEqual([t["arguments"] for t in doc["trials"]], [["-10"]])
            self.assertEqual(doc["trials"][0]["outcome"]["value"], "-10")
            receipt.write_bytes(first.stdout)
            check = run("--verify", receipt)
            self.assertEqual((check.returncode, check.stdout), (4, first.stdout))
            receipt.write_bytes(first.stdout + b" ")
            stale = run("--verify", receipt)
            self.assertEqual((stale.returncode, stale.stdout), (2, b""))
            self.assertEqual(source.read_text(), text)
