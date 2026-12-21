"""Reconcile the capture directly with the pinned upstream groups, offline."""

from copy import deepcopy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("schema_suite", HERE / "suite.py")
suite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(suite)


class ReferenceSuite(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = (HERE / "local.json").read_bytes()
        cls.report = json.loads(cls.raw)

    def test_independent_inventory(self):
        tests = HERE / "upstream/validation/tests"
        files = sorted(tests.glob("*.json"))
        self.assertEqual(len(files), 10)
        hashes = (HERE / "SHA256SUMS").read_text().splitlines()
        for path in [HERE / "upstream/LICENSE", *files]:
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertIn(f"{digest}  {path.relative_to(HERE / 'upstream')}", hashes)
        rows = self.report["groups"]
        selected = {}
        for file in files:
            for i, group in enumerate(json.loads(file.read_bytes())["tests"]):
                if file.stem == "required" and i in (0, 3):
                    self.assertEqual(group["compatibility"], "=3")
                    continue
                selected[f"{file.stem}/{i}"] = [t["valid"] for t in group["tests"]]
        self.assertEqual(set(rows), set(selected))
        self.assertEqual(len(rows), 46)
        self.assertEqual(sum(sum(flags) for flags in selected.values()), 84)
        refused = executed = 0
        for key, expected in selected.items():
            row = rows[key]
            self.assertEqual(row["expected"], expected)
            if "refusal" in row:
                self.assertNotIn("codes", row)
                refused += len(expected)
            else:
                self.assertEqual([x == 0 for x in row["codes"]], expected, key)
                executed += len(row["codes"])
        self.assertEqual((refused, executed), (0, 149))
        self.assertEqual(
            self.report["counts"],
            dict(selected=149, refused=0, executed=149, matched=149, mismatched=0),
        )

    def test_offline(self):
        self.assertEqual(
            hashlib.sha256(self.raw).hexdigest(),
            "e15352a3e05c1e2b6abd375b1a13578ed10176a9857406c683d1079fa6eb700c",
        )
        with patch("subprocess.run", side_effect=AssertionError("unexpected process")):
            self.assertEqual(suite.check(self.raw), self.report)

    def test_source_drift(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name)
            (path / "LICENSE").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "LICENSE"):
                list(suite.groups(path))
            (path / "LICENSE").write_bytes((HERE / "upstream/LICENSE").read_bytes())
            source = Path("validation/tests/anyOf.json")
            (path / source).parent.mkdir(parents=True)
            data = (HERE / "upstream" / source).read_bytes()
            (path / source).write_bytes(
                data.replace(b'"valid": true', b'"valid": false', 1)
            )
            with self.assertRaisesRegex(ValueError, "anyOf"):
                list(suite.groups(path))

    def test_refusal_cannot_be_a_validation(self):
        # Synthetic control outside the pinned population. Exercise real v2 admission.
        key = "control/0"
        group = dict(
            description="unsupported keyword",
            schema={"format": "unknown"},
            tests=[dict(data=1, valid=True), dict(data="example", valid=True)],
        )
        with patch.object(suite, "groups", return_value=[(key, group)]):
            with self.assertRaises(ValueError):
                suite.measure(self.fail)
            with patch.dict(suite.REFUSALS, {key: ("keyword", "/format")}):
                report = suite.measure(self.fail)
                self.assertEqual(
                    report["counts"],
                    dict(selected=2, refused=2, executed=0, matched=0, mismatched=0),
                )
                row = report["groups"][key]
                self.assertEqual(
                    row.pop("refusal"), dict(code="keyword", path="/format")
                )
                row["codes"] = [0, 0]
                with self.assertRaises(ValueError):
                    suite.check(suite.encode(report))
                group["schema"] = {}
                with self.assertRaises(ValueError):
                    suite.measure(self.fail)

    def test_missing_and_changed_answers(self):
        for codes in (
            [0],
            [0, 0, 0, 0],
            [0, 0, 1, 0],
            [0, 0, 2, 0],
            [0, 0, 99, 0],
            [False, 0, 3, 0],
        ):
            report = deepcopy(self.report)
            report["groups"]["minItems/0"]["codes"] = codes
            with self.subTest(codes=codes), self.assertRaises(ValueError):
                suite.check(suite.encode(report))
        report = deepcopy(self.report)
        report["groups"]["minItems/0"]["expected"][2] = True
        with self.assertRaises(ValueError):
            suite.check(suite.encode(report))

    def test_mismatch_count(self):
        def wrong(key, raw, values):
            codes = self.report["groups"][key]["codes"].copy()
            if key == "minItems/0":
                codes[2] = 0
            return codes

        counts = suite.measure(wrong)["counts"]
        self.assertEqual(
            counts,
            dict(selected=149, refused=0, executed=149, matched=148, mismatched=1),
        )

    def test_removed_group_and_changed_totals(self):
        for part in ("counts", "groups"):
            report = deepcopy(self.report)
            if part == "groups":
                del report[part]["anyOf/1"]
            else:
                report[part]["executed"] -= 1
            with self.subTest(part=part), self.assertRaises(ValueError):
                suite.check(suite.encode(report))

    def test_interpreter_transport(self):
        self.assertEqual(suite.unpack(1030004, 3, 5), [4, 0, 3])
        for result in (0, 100, 1000001, 1000002, 1000005, 1000099, 2000000):
            with self.subTest(result=result), self.assertRaises(ValueError):
                suite.unpack(result, 3, 5)


if __name__ == "__main__":
    unittest.main()
