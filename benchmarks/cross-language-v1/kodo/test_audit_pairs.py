import unittest
import os
from pathlib import Path
from copy import deepcopy
from unittest.mock import patch
from audit_pairs import (
    audit,
    collection_value,
    scalar_value,
    valid_hash,
    decode,
    identical,
)
from native_pairs import inputs, ALL_TASKS
from verify import PIN, HERE


class EvidenceAudit(unittest.TestCase):
    def test_scalar_oracles_and_negative_division(self):
        values = [
            ("abs_val(-9)", "abs_val", 9),
            ("clamp(20, 2, 8)", "clamp", 8),
            ("max_two(-2, 3)", "max_two", 3),
            ("bounded_add(3, 5)", "bounded_add", 8),
            ("safe_div(-7, 2)", "safe_div", -3),
            ("factorial(5)", "factorial", 120),
            ("fib(10)", "fib", 55),
            ("gcd(12, 8)", "gcd", 4),
            ("power(3, 4)", "power", 81),
            ("isqrt(26)", "isqrt", 5),
        ]
        for call, function, expected in values:
            with self.subTest(call=call):
                self.assertEqual(scalar_value(call, function), expected)
        for call, function in [
            ("safe_div(1, 0)", "safe_div"),
            ("other(1)", "fib"),
            ("fib(1);foo()", "fib"),
        ]:
            with self.assertRaises((ValueError, TypeError)):
                scalar_value(call, function)

    def test_exact_json_and_bounded_oracles(self):
        self.assertFalse(identical([1], [True]))
        with self.assertRaises(ValueError):
            decode(b'{"case":1,"case":2}')
        for name, expr in [
            ("power", "power(10, 20000000)"),
            ("fib", "fib(99999999)"),
            ("factorial", "factorial(1000)"),
        ]:
            with self.assertRaises(ValueError):
                scalar_value(expr, name)

    @unittest.skipUnless(os.getenv("KODO"), "set KODO to the pinned checkout")
    def test_real_receipts_reject_drift_and_missing_work(self):
        repo = Path(os.environ["KODO"])
        original = [
            decode((HERE / name).read_bytes())
            for name in (
                "local-baseline.json",
                "local-check.json",
                "local-collections.json",
                "cases.json",
            )
        ]
        frozen = {task: inputs(repo, task) for task in ALL_TASKS}
        with patch("audit_pairs.inputs", side_effect=lambda r, t: frozen[t]):
            self.assertEqual(audit(repo, *original)["native_cases"], 20)
            for change in (
                lambda r: r[0]["cases"].pop(),
                lambda r: r[0]["cases"].__setitem__(1, r[0]["cases"][0]),
                lambda r: r[0]["cases"][0]["kodo"].update(build_status=False),
                lambda r: r[0]["cases"][0]["kodo"].update(stdout="6\\n"),
                lambda r: r[1]["cases"][0].update(source_sha256="sha256:" + "0" * 64),
                lambda r: r[1]["cases"][0]["checked_calls"][2].update(value=False),
                lambda r: r[2]["cases"][-1]["vectors"][-1]["output"].pop(),
                lambda r: r[2]["cases"][0]["prompt_values"].reverse(),
                lambda r: r[3]["v002"].pop(),
            ):
                damaged = deepcopy(original)
                change(damaged)
                with self.assertRaises(ValueError):
                    audit(repo, *damaged)

    def test_collection_oracles(self):
        self.assertEqual(collection_value("v011", ([1, -3, 4],)), 2)
        self.assertEqual(collection_value("v012", ([4, -2, 4],)), -2)
        self.assertEqual(collection_value("v013", ([4, -2, 4],)), 4)
        self.assertEqual(collection_value("v014", ([3, 1, 1], 1)), 1)
        self.assertEqual(collection_value("v018", ([1, 3], 2)), -1)
        self.assertEqual(collection_value("v015", ([-1, 0, 3],)), 1)
        self.assertEqual(collection_value("v016", (2, 7)), 7)
        self.assertEqual(collection_value("v017", ([8, 3], 1)), 3)
        self.assertEqual(collection_value("v019", ([3, 1, 3],)), [1, 3, 3])
        self.assertEqual(collection_value("v020", ([1, 4], [2, 5])), [1, 2, 4, 5])
        with self.assertRaises(ValueError):
            collection_value("unknown", ([],))

    def test_rejects_receipt_mismatch_before_upstream_io(self):
        digest = "sha256:" + "a" * 64
        base = {
            "schema": "semaprax.kodo-native-baseline.v1",
            "kodo_commit": PIN,
            "tools": {"kodoc": digest, "kodo_runtime": digest},
            "cases": [],
        }
        scalar = {
            "schema": "semaprax.kodo-vericoding-check.v1",
            "kodo_commit": PIN,
            "compiler_sha256": digest,
            "cases": [],
        }
        collection = {
            "schema": "semaprax.kodo-collection-check.v1",
            "compiler_sha256": "sha256:" + "b" * 64,
            "cases": [],
        }
        with self.assertRaisesRegex(ValueError, "compiler identity mismatch"):
            audit(None, base, scalar, collection, {})
        collection["compiler_sha256"] = digest
        with self.assertRaisesRegex(ValueError, "baseline inventory"):
            audit(None, base, scalar, collection, {})
        base["tools"]["kodo_runtime"] = "sha256:SHORT"
        with self.assertRaisesRegex(ValueError, "native tool identities"):
            audit(None, base, scalar, collection, {})
        self.assertTrue(valid_hash(digest))
        self.assertFalse(valid_hash("sha256:" + "A" * 64))


if __name__ == "__main__":
    unittest.main()
