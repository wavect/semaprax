"""Opt-in IEEE tuple proofs, exact witnesses and independent receipt checks."""

import copy
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "verification_audit"))
Z3 = importlib.util.find_spec("z3") is not None
if Z3:
    import record_contracts as records
    import contract_exercise
    import exercise_sampling
    import exercise_tuple
    import exercise_tuple_check as audit
    import review
    import tuple_float
    import z3

SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
NEGATIVE_ZERO = "f64:8000000000000000"
SOURCE = """module floats;
@id("floats.swap") fn swap(t:(f64,f64))->(f64,f64)
    requires t.0 == t.0 && t.1 == t.1
    ensures result.0 == t.1
    ensures result.1 == t.0
{ let (a, b) = t; (b, a) }
@id("floats.mixed") fn mixed(t:(f32,i64))->(i64,f32)
    ensures result.0 == t.1
    ensures result.1 == t.0 || (t.0 != t.0 && result.1 != result.1)
{ let (a, b) = t; (b, a) }
@id("floats.main") fn main()->i64 { 0 }
"""
NEGATIVE = """module zeros;
@id("zeros.keep") fn keep(t:(f64,bool))->(f64,bool)
    requires t.0 == 0.0 && 1.0 / t.0 < 0.0
    ensures 1.0 / result.0 < 0.0
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("zeros.main") fn main()->i64 { 0 }
"""
NAN = """module nans;
@id("nans.keep") fn keep(t:(f64,bool))->(f64,bool)
    requires t.0 != t.0
    ensures result.0 != result.0
    ensures result.1 == t.1
{ let (a, b) = t; (a, b) }
@id("nans.main") fn main()->i64 { 0 }
"""


@unittest.skipUnless(Z3, "local z3-solver required")
class FloatWire(unittest.TestCase):
    def test_bits_round_trip_through_both_decoders(self):
        for ty, bits, source in (
            ("f64", "0000000000000000", "0.0"),
            ("f64", "8000000000000000", "-0.0"),
            ("f64", "3ff8000000000000", "1.5"),
            ("f64", "7ff0000000000000", "(1.0 / 0.0)"),
            ("f64", "fff0000000000000", "(-1.0 / 0.0)"),
            ("f64", "0000000000000001", "5.0e-324"),
            ("f64", "nan", "(0.0 / 0.0)"),
            ("f32", "80000000", "-0.0f32"),
            ("f32", "00000001", None),
            ("f32", "7f7fffff", None),
            ("f32", "nan", "(0.0f32 / 0.0f32)"),
        ):
            with self.subTest(ty=ty, bits=bits):
                value = f"{ty}:{bits}"
                spelled = exercise_tuple._scalar(ty, value)
                self.assertEqual(audit.float_value(ty, value), (bits, spelled))
                if source is not None:
                    self.assertEqual(spelled, source)
                concrete = records.constant(ty, value)
                self.assertEqual(tuple_float.read(concrete, z3.simplify, ty), value)
                self.assertEqual(
                    tuple_float.guard("spxTuple.first", ty, value),
                    audit.float_guard("spxTuple.first", ty, value),
                )

    def test_hostile_values_are_refused(self):
        for ty, value in (
            ("f64", "8000000000000000"),
            ("f64", "f32:80000000"),
            ("f64", "f64:7ff8000000000000"),
            ("f64", "f64:fff8000000000001"),
            ("f64", "f64:3FF0000000000000"),
            ("f64", "f64:00000000"),
            ("f64", "f64:nan\n"),
            ("f64", "-0.0"),
            ("f32", "f32:7fc00000"),
        ):
            for parse in (exercise_tuple._scalar, audit.float_value):
                with self.subTest(value=value), self.assertRaises(ValueError):
                    parse(ty, value)

    def test_operators_follow_ieee_comparison(self):
        def holds(op, left, right):
            a, b = (records.constant("f64", v) for v in (left, right))
            kind, term = tuple_float.binary(op, "f64", a, b)
            self.assertEqual(kind, "bool")
            return z3.is_true(z3.simplify(term))

        zero, nan, one = tuple_float.zero("f64"), "f64:nan", tuple_float.one("f64")
        self.assertTrue(holds("==", zero, NEGATIVE_ZERO))
        self.assertFalse(holds("<", NEGATIVE_ZERO, zero))
        self.assertTrue(holds("!=", nan, nan))
        for op in ("==", "<", "<=", ">", ">="):
            self.assertFalse(holds(op, nan, one))
        with self.assertRaises(ValueError):
            tuple_float.binary("%", "f64", *[records.constant("f64", one)] * 2)
        _, quotient = tuple_float.binary(
            "/", "f64", *[records.constant("f64", v) for v in (one, NEGATIVE_ZERO)]
        )
        self.assertEqual(
            tuple_float.read(quotient, z3.simplify), "f64:fff0000000000000"
        )

    def test_literal_graph_and_witness_text_are_bound(self):
        def node(kind, **extra):
            return dict(
                id="e", kind=kind, type_id="f64", ownership_mode="value", **extra
            )

        zero = node("float64", bits="0000000000000000", value="0.0")
        negative = node("unary", op="-", value=zero)
        nan = node("binary", op="/", left=zero, right=zero)
        self.assertEqual(tuple_float.render(negative, "f64"), "-0.0")
        self.assertEqual(tuple_float.render(nan, "f64"), "(0.0 / 0.0)")
        call = node("call", callee="other", args=[])
        for hostile in (call, dict(nan, op="*"), dict(nan, right=negative)):
            with self.assertRaises(ValueError):
                tuple_float.render(hostile, "f64")
        record = dict(
            kind="construct_record", fields=[dict(field="first", value=negative)]
        )
        tuple_float.bind_argument(record, "T { first: -0.0 }")
        with self.assertRaises(ValueError):
            tuple_float.bind_argument(record, "T { first: 0.0 }")

    def test_sampling_and_reduction_keep_canonical_bits(self):
        self.assertEqual(
            exercise_sampling.scalar("f64", 0x7FF8000000000001, 0), "f64:nan"
        )
        self.assertEqual(exercise_sampling.scalar("f64", 1 << 63, 0), NEGATIVE_ZERO)
        self.assertEqual(exercise_sampling.scalar("f32", 1 << 31, 0), "f32:80000000")
        smaller = list(contract_exercise._simplifications([NEGATIVE_ZERO, "2"]))
        self.assertTrue(smaller)
        self.assertTrue(all(values[0] == NEGATIVE_ZERO for values in smaller))


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and Z3, "absolute SPX and local z3-solver required"
)
class FloatProofs(unittest.TestCase):
    ARGS = ("--exercise", "--exercise-limit", "16", "--strict-coverage")

    def setUp(self):
        work = tempfile.TemporaryDirectory(
            prefix="tuple-float-", dir=os.environ.get("TMPDIR")
        )
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()

    def run_proof(self, text, code, *extra):
        source = self.root / "input.spx"
        source.write_text(text)
        result = subprocess.run(
            [SPX, "verify", "--contracts", str(source), "--solver", SOLVER]
            + ["--scratch", str(self.root), "--full", *map(str, extra)],
            cwd=self.root,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(
            result.returncode, code, (result.stdout[-1500:], result.stderr)
        )
        return result.stdout, json.loads(result.stdout)

    def refuted(self, text, identity):
        _, report = self.run_proof(text, 3)
        rows = report["analysis"]["functions"]
        row = next(row for row in rows if row["id"] == identity)
        self.assertEqual(row["status"], "refuted")
        self.assertEqual(row["witness"]["replay"]["mode"], "interpreter_trace")
        return row["witness"]["argument"]

    def test_direct_and_mixed_proof_with_exact_receipt(self):
        raw, good = self.run_proof(SOURCE, 0, *self.ARGS)
        self.assertEqual(
            (good["status"], good["exercise"]["status"]), ("proved", "passed")
        )
        rows = {row["id"]: row for row in good["exercise"]["functions"]}
        for row in rows.values():
            self.assertTrue(all(case["exact_tuple_match"] for case in row["cases"]))
        values = {
            field["value"]
            for row in rows.values()
            for case in row["cases"]
            for field in case["expected"]["fields"]
        }
        self.assertLessEqual({NEGATIVE_ZERO, "f32:80000000", "f32:nan"}, values)
        receipt = self.root / "proof.json"
        receipt.write_bytes(raw)
        replayed, _ = self.run_proof(SOURCE, 0, *self.ARGS, "--replay", receipt)
        self.assertEqual(replayed, raw)

    def test_zero_sign_and_nan_domains(self):
        for text, value in ((NEGATIVE, NEGATIVE_ZERO), (NAN, "f64:nan")):
            with self.subTest(value=value):
                _, good = self.run_proof(text, 0, *self.ARGS)
                (row,) = good["exercise"]["functions"]
                self.assertTrue(row["cases"])
                for case in row["cases"]:
                    self.assertEqual(case["expected"]["fields"][0]["value"], value)
                    self.assertIs(case["exact_tuple_match"], True)
                self.check_audit(text, case)

    def check_audit(self, text, case):
        """Validate one real helper, then reject forged values and comparisons."""
        compiler, source = Path(SPX), text.encode()
        before, binary = review.compile_snapshot(compiler, source)
        wrapped = source + case["wrapper_suffix"].encode()
        after, _ = review.compile_snapshot(compiler, wrapped, binary)
        graph = review.decode(before)
        helper = next(
            n for n in review.decode(after)["nodes"] if n["id"] == case["selector"]
        )
        (target,) = helper["calls"]
        node = next(n for n in graph["nodes"] if n["id"] == target)
        audit.validate(graph, node, helper, case, source)

        forged = copy.deepcopy(case)
        forged["expected"]["fields"][0]["value"] = tuple_float.zero("f64")
        with self.assertRaises(ValueError):
            audit.validate(graph, node, helper, forged, source)
        changed = copy.deepcopy(helper)
        pending = [changed["body"]["tail"]["condition"]]
        while pending:
            item = pending.pop()
            if item["kind"] == "binary" and item["op"] == "&&":
                pending.extend((item["left"], item["right"]))
            elif item["op"] in ("<", "!="):
                item["op"] = ">"
        self.assertNotEqual(changed, helper)
        with self.assertRaises(ValueError):
            audit.validate(graph, node, changed, case, source)

    def test_wrong_order_nan_and_lost_zero_sign_are_refuted(self):
        wrong = SOURCE.replace(
            "{ let (a, b) = t; (b, a) }", "{ let (a, b) = t; (a, b) }", 1
        )
        self.assertNotEqual(wrong, SOURCE)
        self.refuted(wrong, "floats.swap")

        identity = NAN.replace("    requires t.0 != t.0\n", "").replace(
            "result.0 != result.0", "result.0 == t.0"
        )
        self.assertIn("(0.0 / 0.0)", self.refuted(identity, "nans.keep"))

        # Ordinary equality would accept this body: +0.0 == -0.0.
        lost = NEGATIVE.replace("; (a, b) }", "; (0.0, b) }")
        self.assertNotEqual(lost, NEGATIVE)
        self.assertIn("first: -0.0", self.refuted(lost, "zeros.keep"))

    def test_unmodeled_float_shapes_stay_incomplete(self):
        call = NAN.replace("; (a, b) }", "; (f64_abs(a), b) }")
        scalar = NAN.replace("(t:(f64,bool))", "(x:f64)")
        scalar = scalar.replace("requires t.0 != t.0", "requires x != x")
        scalar = scalar.replace("result.1 == t.1", "result.1")
        scalar = scalar.replace("{ let (a, b) = t; (a, b) }", "{ (x, true) }")
        for text in (call, scalar):
            with self.subTest(text=text):
                _, report = self.run_proof(text, 4)
                self.assertEqual(report["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
