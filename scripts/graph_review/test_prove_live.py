"""Live end-to-end checks; SPX and the Python z3 package are opt-in."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPX = os.environ.get("SPX")
CLI = Path(__file__).with_name("prove_body.py").resolve()
Z3 = importlib.util.find_spec("z3") is not None


def source(requires=(), ensures=("result == 0",), body="0"):
    contracts = "".join(f"    requires {clause}\n" for clause in requires)
    contracts += "".join(f"    ensures {clause}\n" for clause in ensures)
    return (
        f'module rates;\n\n@id("rates.rate")\n'
        f"fn rate(x: i64) -> i64\n{contracts}{{\n    {body}\n}}\n\n"
        '@id("app.main")\nfn main() -> i64\n'
        "    ensures result == 0\n{\n    0\n}\n"
    )


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and Z3,
    "set absolute SPX and install z3-solver for live proof tests",
)
class LiveProof(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.scratch = self.root / "scratch"
        self.scratch.mkdir()
        self.file = self.root / "candidate.spx"

    def run_cli(self, text, *options):
        self.file.write_text(text, encoding="utf-8")
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(CLI),
                "--source",
                str(self.file),
                "--compiler",
                SPX,
                "--scratch",
                str(self.scratch),
                *map(str, options),
            ],
            capture_output=True,
            text=True,
            timeout=120,
        )
        if proc.returncode == 2:
            self.assertEqual(proc.stdout, "", proc.stderr)
            self.fail(f"CLI error: {proc.stderr}")
        return proc, json.loads(proc.stdout)

    def rate(self, report):
        return next(row for row in report["rows"] if row["id"] == "rates.rate")

    def test_ordered_ensures_and_replay(self):
        proc, report = self.run_cli(
            source(ensures=("result == 0", "result == 1", "result == 2"))
        )
        self.assertEqual(proc.returncode, 3)
        self.assertEqual(report["schema"], "semaprax.body-proof.v1")
        self.assertEqual(report["status"], "refuted")
        clauses = [
            o for o in self.rate(report)["obligations"] if o["phase"] == "ensures"
        ]
        self.assertEqual(
            [o["status"] for o in clauses], ["proved", "refuted", "blocked"]
        )
        self.assertEqual(clauses[1]["reason"], "postcondition")
        self.assertEqual(clauses[1]["index"], 1)
        self.assertTrue(
            {"interpreter", "trace", "clause"} <= clauses[1]["replay"].keys()
        )
        self.assertIsNotNone(clauses[1]["replay"]["clause"])

    def test_precondition_arithmetic_and_lazy_guard(self):
        proc, report = self.run_cli(source(requires=("x + 1 > 0",)))
        self.assertEqual(proc.returncode, 3)
        failure = next(
            o for o in self.rate(report)["obligations"] if o["phase"] == "requires"
        )
        self.assertEqual(
            (failure["status"], failure["reason"]), ("refuted", "arithmetic")
        )
        self.assertEqual(failure["args"], [str(2**63 - 1)])
        proc, report = self.run_cli(
            source(requires=("x < 9223372036854775807 && x + 1 > 0",))
        )
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(report["status"], "proved")

    def test_no_guarantees_and_bad_body(self):
        proc, report = self.run_cli(source(ensures=()))
        self.assertEqual(proc.returncode, 4)
        self.assertEqual(self.rate(report)["status"], "incomplete")
        proc, report = self.run_cli(source(body="x + 1"))
        self.assertEqual(proc.returncode, 3)
        body = next(o for o in self.rate(report)["obligations"] if o["phase"] == "body")
        self.assertEqual((body["status"], body["reason"]), ("refuted", "arithmetic"))
        self.assertIsNone(body["replay"]["clause"])

    def test_receipt_replay_and_stale_source(self):
        text = source()
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 0)
        receipt = self.root / "receipt.json"
        receipt.write_text(proc.stdout, encoding="utf-8")
        proc, replay = self.run_cli(text, "--verify", receipt)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(replay, report)
        self.file.write_text(source(body="1"), encoding="utf-8")
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(CLI),
                "--source",
                str(self.file),
                "--compiler",
                SPX,
                "--scratch",
                str(self.scratch),
                "--verify",
                str(receipt),
            ],
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(proc.stdout, "")

    def test_baseline_stricter_input_and_compact(self):
        baseline = self.root / "baseline.spx"
        baseline.write_text(source(requires=("x >= 0",)), encoding="utf-8")
        proc, report = self.run_cli(source(requires=("x > 0",)), "--baseline", baseline)
        self.assertEqual(proc.returncode, 3)
        self.assertEqual(report["comparison"]["status"], "breaking")
        proc, compact = self.run_cli(source(), "--compact")
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(compact["schema"], "semaprax.compact-body-proof.v1")
        self.assertRegex(compact["receipt"], r"^sha256:[0-9a-f]{64}$")
        self.assertTrue(all(len(row) == 3 for row in compact["rows"]))

    def test_empty_domain_and_unsupported_callee_never_pass(self):
        for text, reason in (
            (source(requires=("x > 0", "x < 0")), "impossible preconditions"),
            (
                source(body="aux(x)")
                + '@id("aux") fn aux(x:i64)->i64 ensures result == x { x }\n',
                "unsupported",
            ),
        ):
            proc, report = self.run_cli(text)
            self.assertEqual(proc.returncode, 4)
            self.assertIn(
                reason, [o["reason"] for o in self.rate(report)["obligations"]]
            )

    def test_standard_word_range_and_modular_result(self):
        import body_proof
        import body_terms
        import impact
        import review
        import z3

        package = CLI.parents[2] / "std/num-overflow/src/overflow.spx"
        library = package.read_text(encoding="utf-8")
        identity = "std.num.overflow.wrapping_mul_add_u32"
        start = library.index(f'@id("{identity}")')
        helper = library[start : library.index("\n@id(", start)]
        # The first inventory root is disconnected from the word function.
        text = (
            'module words;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
            + helper
        )
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual([row["id"] for row in report["rows"]], ["app.main", identity])
        data = text.encode()
        raw, binary = review.compile_snapshot(Path(SPX), data)
        self.assertEqual(report["graph"], review.digest(raw))
        with self.assertRaisesRegex(ValueError, "unsupported call target"):
            impact.checked(raw, data, binary)
        _, nodes, _ = impact.checked(raw, data, binary, allow_bitwise=True)
        terms = body_terms.lower(nodes[identity], allow_bitwise=True)
        self.assertEqual(terms.pre, [])
        # Independent 32-bit modular specification. The graph body uses
        # checked 64-bit intermediates and a signed representative instead.
        a, b, c = [z3.Extract(31, 0, arg) for arg in terms.args]
        expected = z3.ZeroExt(32, a * b + c)
        mismatch = z3.Or(z3.Not(terms.body[1]), terms.body[0] != expected)
        self.assertEqual(body_proof._check([mismatch], terms.args), ("unsat", None))
        graph = review.decode(raw)
        next(n for n in graph["nodes"] if n.get("id") == identity)["id"] = (
            "core.num.i64_bit_and"
        )
        with self.assertRaisesRegex(ValueError, "ambiguous builtin identity"):
            impact.checked(review.encode(graph), data, binary, allow_bitwise=True)

    def test_fixed_fixture_word_branch_is_safe_and_modular(self):
        import body_proof
        import body_terms
        import impact
        import review
        import z3

        fixtures = CLI.parents[2] / "benchmarks/bend2-law-v1/fixtures/reachable-pair-v1"
        branches = []
        for name in ("plain-fixed.spx", "pair-fixed.spx"):
            lines = (fixtures / name).read_text(encoding="utf-8").splitlines()
            matches = [line for line in lines if line.startswith("    if rare {")]
            self.assertEqual(len(matches), 1)
            self.assertIn("} else {", matches[0])
            branches.append(
                matches[0].split("} else {", 1)[1].rsplit("}", 1)[0].strip()
            )
        self.assertEqual(branches[0], branches[1])
        text = (
            'module words;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
            '@id("words.branch") fn branch(acc: i64, n: i64) -> i64 '
            "ensures result >= 0 && result <= 4294967295 { " + branches[0] + " }\n"
        )
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(
            [row["id"] for row in report["rows"]], ["app.main", "words.branch"]
        )
        data = text.encode()
        raw, binary = review.compile_snapshot(Path(SPX), data)
        self.assertEqual(report["graph"], review.digest(raw))
        _, nodes, _ = impact.checked(raw, data, binary, allow_bitwise=True)
        terms = body_terms.lower(nodes["words.branch"], allow_bitwise=True)
        self.assertEqual(terms.pre, [])
        acc, n = [z3.Extract(31, 0, arg) for arg in terms.args]
        expected = z3.ZeroExt(32, acc * z3.BitVecVal(31, 32) + n)
        mismatch = z3.Or(z3.Not(terms.body[1]), terms.body[0] != expected)
        self.assertEqual(body_proof._check([mismatch], terms.args), ("unsat", None))

        # A final mask cannot make an earlier checked multiplication safe.
        unsafe = text.replace("(acc & mask) * 31", "acc * 31")
        self.assertNotEqual(unsafe, text)
        data = unsafe.encode()
        raw, binary = review.compile_snapshot(Path(SPX), data)
        _, nodes, _ = impact.checked(raw, data, binary, allow_bitwise=True)
        terms = body_terms.lower(nodes["words.branch"], allow_bitwise=True)
        safety = z3.substitute(
            terms.body[1],
            (terms.args[0], z3.BitVecVal((1 << 63) - 1, 64)),
            (terms.args[1], z3.BitVecVal(0, 64)),
        )
        self.assertTrue(z3.is_false(z3.simplify(safety)))

    def test_bitwise_mask_does_not_hide_overflow(self):
        text = source(body="i64_bit_and(x + 1, 0)").replace("app.main", "z.main")
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 3)
        failure = next(
            o for o in self.rate(report)["obligations"] if o["phase"] == "body"
        )
        self.assertEqual(failure["args"], [str(2**63 - 1)])
        self.assertEqual(failure["replay"]["status"]["code"], 1)

    def test_word_shift_proves_signed_results_and_lazy_guard(self):
        expression = (
            "if i64_bit_not(0) == -1 && "
            "i64_shl(1, 63) == -9223372036854775807 - 1 && "
            "i64_shr(-7, 1) == -4 && i64_ushr(-1, 1) == 9223372036854775807 "
            "{ if x == 0 { 0 } else { i64_shl(1, 64) } } else { 1 }"
        )
        proc, report = self.run_cli(source(requires=("x == 0",), body=expression))
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(self.rate(report)["status"], "proved")

    def test_word_shift_conversion_failures_replay_each_phase(self):
        cases = (
            ("requires", source(requires=("i64_shl(1, 64) == 0",))),
            ("body", source(body="i64_shr(1, -1)")),
            ("ensures", source(ensures=("i64_ushr(1, 64) == 0",))),
        )
        for phase, text in cases:
            with self.subTest(phase=phase):
                proc, report = self.run_cli(text)
                self.assertEqual(proc.returncode, 3)
                failure = next(
                    o for o in self.rate(report)["obligations"] if o["phase"] == phase
                )
                self.assertEqual(
                    (failure["status"], failure["reason"]), ("refuted", "conversion")
                )
                status = failure["replay"]["status"]
                self.assertEqual(
                    (status["domain_id"], status["class"], status["code"]),
                    ("semaprax.convert.v1", "adapter", 1),
                )

    def test_word_shift_operand_failure_precedes_invalid_count(self):
        text = source(requires=("x == 9223372036854775807",), body="i64_shl(x + 1, 64)")
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 3)
        failure = next(
            o for o in self.rate(report)["obligations"] if o["phase"] == "body"
        )
        self.assertEqual(
            (failure["status"], failure["reason"]), ("refuted", "arithmetic")
        )
        status = failure["replay"]["status"]
        self.assertEqual(
            (status["domain_id"], status["class"], status["code"]),
            ("semaprax.arithmetic.v1", "arithmetic", 1),
        )

    def test_bool_witness_and_trace(self):
        text = source(ensures=("result == x",), body="false").replace(
            "rate(x: i64) -> i64", "rate(x: bool) -> bool"
        )
        proc, report = self.run_cli(text)
        self.assertEqual(proc.returncode, 3)
        failure = self.rate(report)["obligations"][-1]
        self.assertEqual(failure["args"], ["true"])
        self.assertTrue(failure["replay"]["clause"].endswith("ensures.0"))

    def test_untaken_fault_and_unused_checked_initializer(self):
        proc, _ = self.run_cli(source(body="if x == 0 { 0 } else { 0 / x }"))
        self.assertEqual(proc.returncode, 0)
        proc, report = self.run_cli(source(body="let y = x + 1; 0"))
        self.assertEqual(proc.returncode, 3)
        failure = self.rate(report)["obligations"][1]
        self.assertEqual(failure["args"], [str(2**63 - 1)])
        self.assertEqual(failure["replay"]["status"]["code"], 1)

    def test_reached_arithmetic_error_in_postcondition(self):
        proc, report = self.run_cli(source(ensures=("result == 0", "42 / x == result")))
        self.assertEqual(proc.returncode, 3)
        failure = self.rate(report)["obligations"][-1]
        self.assertEqual((failure["reason"], failure["args"]), ("arithmetic", ["0"]))
        self.assertTrue(failure["replay"]["clause"].endswith("ensures.1"))

    def test_reference_cannot_hide_a_bad_body_or_weak_guarantee(self):
        baseline = self.root / "baseline.spx"
        identity = source(ensures=("result == x",), body="x")
        baseline.write_text(identity, encoding="utf-8")
        for post, body_status, relation in [
            ("result == x", "refuted", "compatible"),
            ("true", "proved", "breaking"),
        ]:
            proc, report = self.run_cli(source(ensures=(post,)), "--baseline", baseline)
            self.assertEqual(proc.returncode, 3)
            self.assertEqual(self.rate(report)["status"], body_status)
            self.assertEqual(report["comparison"]["status"], relation)

    def test_output_budget_error_is_atomic(self):
        self.file.write_text(source(), encoding="utf-8")
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                str(CLI),
                "--source",
                str(self.file),
                "--compiler",
                SPX,
                "--scratch",
                str(self.scratch),
                "--max-bytes",
                "1",
            ],
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(proc.stdout, "")


if __name__ == "__main__":
    unittest.main()
