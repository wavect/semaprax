"""Symbolic runtime-count fold residues against independent scalar recurrence."""

import importlib.util
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import fold_contracts  # noqa: E402
import fold_math  # noqa: E402


class RuntimeResidueTests(unittest.TestCase):
    def test_runtime_residue_symbolic_against_direct_recurrence(self):
        seed, steps = z3.BitVecs("seed steps", 64)
        for modulus, multiplier, increment in (
            (1, 31, None),
            (256, 31, None),
            (1000003, 31, None),
            (1, 31, 17),
            (256, 31, 17),
            (1000003, 31, 17),
        ):
            with self.subTest(modulus=modulus, increment=increment):
                proof = fold_contracts.runtime_proof(
                    {"seed_index": 0, "count_index": 1},
                    multiplier,
                    modulus,
                    increment=increment,
                )
                value = fold_contracts.runtime_residue(seed, steps, proof)
                for initial in sorted({0, modulus - 1, (modulus - 1) // 2}):
                    for count in (0, 1, 2, 3, 17, 64):
                        expected = initial
                        for remaining in reversed(range(count)):
                            term = remaining if increment is None else increment
                            expected = (expected * multiplier + term) % modulus
                        actual = z3.simplify(
                            z3.substitute(
                                value,
                                (seed, z3.BitVecVal(initial, 64)),
                                (steps, z3.BitVecVal(count, 64)),
                            )
                        )
                        self.assertEqual(actual.as_signed_long(), expected)

    def test_signed_comparisons_keep_overlapping_bounds_symbolic(self):
        lowerer = fold_contracts.Lowerer({}, {}, allow_bitwise=False)
        x = z3.BitVec("x", 64)
        lowerer.ranges[x] = (0, 1000002)
        for op, limit, expected in (
            ("<", 1000003, True),
            ("<", 1000002, None),
            ("<=", 1000002, True),
            ("<=", -1, False),
            (">=", 0, True),
            (">", 0, None),
            (">", 1000002, False),
            (">=", 1000003, False),
            ("<", 0, False),
        ):
            n = z3.BitVecVal(limit, 64)
            reverse = {"<": ">", "<=": ">=", ">": "<", ">=": "<="}[op]
            for term in (
                lowerer.comparison(op, x, n),
                lowerer.comparison(reverse, n, x),
            ):
                if expected is None:
                    self.assertFalse(z3.is_true(term) or z3.is_false(term))
                    answers = [
                        z3.simplify(z3.substitute(term, (x, z3.BitVecVal(v, 64))))
                        for v in (0, 1000002)
                    ]
                    self.assertNotEqual(z3.is_true(answers[0]), z3.is_true(answers[1]))
                else:
                    self.assertTrue(z3.eq(term, z3.BoolVal(expected)))

    def test_runtime_residue_max_count_matches_fixed_proof(self):
        seed, steps = z3.BitVecs("max_seed max_steps", 64)
        count = 1 << 24
        for modulus, increment in (
            (1, None),
            (256, 17),
            (1000003, None),
            (1 << 32, 17),
        ):
            with self.subTest(modulus=modulus, increment=increment):
                proof = fold_contracts.runtime_proof(
                    {"seed_index": 0, "count_index": 1},
                    31,
                    modulus,
                    increment=increment,
                )
                value = fold_contracts.runtime_residue(seed, steps, proof)
                fixed = fold_math.prove(count, 31, modulus, increment=increment)
                for initial in sorted({0, modulus - 1}):
                    expected = (
                        int(fixed["scale"]) * initial + int(fixed["offset"])
                    ) % modulus
                    actual = z3.simplify(
                        z3.substitute(
                            value,
                            (seed, z3.BitVecVal(initial, 64)),
                            (steps, z3.BitVecVal(count, 64)),
                        )
                    )
                    self.assertEqual(actual.as_signed_long(), expected)

    def test_runtime_residue_rejects_full_range_overflow_and_wide_modulus(self):
        for multiplier, modulus, increment in (
            ((1 << 63) - 1, 2, None),
            ((1 << 63) - 1, 2, 17),
            (1, (1 << 32) + 1, None),
        ):
            with self.subTest(
                multiplier=multiplier, modulus=modulus, increment=increment
            ):
                with self.assertRaises(ValueError):
                    fold_contracts.runtime_proof(
                        {"seed_index": 0, "count_index": 1},
                        multiplier,
                        modulus,
                        increment=increment,
                    )


if __name__ == "__main__":
    unittest.main()
