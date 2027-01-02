"""Inventory and negative controls for the ground data operation checks."""

import importlib.util
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest import mock

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_data as data

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_returning_row_required_even_if_refusal_is_covered(self):
        table = data.inventory()
        self.assertEqual((table["missing"], table["stale"]), ([], []))
        remaining = [
            row for row in data.CASES if row.name != "slice" and row.name != "lazy"
        ]
        self.assertEqual(data.inventory(remaining)["missing"], ["core.string.slice"])

    def test_record_conversion_and_helpers_require_returning_rows(self):
        for key in (
            "core.num.usize_from_i64",
            "data.string_scalar_at",
            "data.string_ends_with",
        ):
            with self.subTest(key=key):
                remaining = [row for row in data.CASES if row.key != key or row.failure]
                self.assertIn(key, data.inventory(remaining)["missing"])
        self.assertTrue(
            any(
                row.key == "core.num.usize_from_i64" and row.failure
                for row in data.CASES
            )
        )

    def test_wrong_failure_and_unexpected_success_are_distinct(self):
        row = next(r for r in data.CASES if r.name == "range-first")
        fault = data.backends.failed("semaprax.text.v1", 1)
        wrong = data.backends.failed("semaprax.text.v1", 2)
        ok = dict(kind="returned", value=0)
        self.assertEqual(
            data.compare(row, fault, wrong, "interpreter")["status"], "disagreement"
        )
        self.assertEqual(
            data.compare(row, ok, ok, "interpreter")["status"], "malformed"
        )


def value(number):
    return dict(kind="returned", value=number)


def result(row, target, status):
    """Build the record that a probe with this outcome would give."""
    sides = {}
    if status in ("agreed", "disagreement"):
        sides = dict(expected=value(1), actual=value(int(status == "agreed")))
    return dict(name=row.name, key=row.key, target=target, status=status, **sides)


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Reduction(unittest.TestCase):
    def test_rows_rebuild_exactly(self):
        for row in data.CASES:
            self.assertEqual(data.rebuild(row, data.inputs(row)), row)
        full = data.BY_NAME["text-full"]
        self.assertIn('m = map_set(m, "e\u0301", 1); 0', full.body)
        self.assertIn('m = map_set(m, "\u00e9", 7); ', full.body)
        for trial in data.candidates(full, data.inputs(full)):
            self.assertEqual(len(set(trial[:3])), 3)

    def test_only_the_same_disagreement_is_kept(self):
        row = data.BY_NAME["last"]
        outcomes = {
            (): "timeout",
            (42,): "unknown",
            (-7,): "other",
            (0, 42): "unsupported",
            (1, 42): "rejected",
            (-1, 42): "malformed",
            (2, 42): "agreed",
            (-3, 42): "disagreement",
        }

        def execute(checker, rows, predictor, *, representatives):
            (trial,) = rows
            self.assertEqual((checker.hosts, representatives), ({}, set()))
            status = outcomes.get(trial.argument, "agreed")
            if status != "other":
                return [result(trial, "interpreter", status)]
            fault = data.backends.failed("semaprax.vec.v1", 2)
            return [dict(result(trial, "interpreter", "disagreement"), actual=fault)]

        checker = SimpleNamespace(hosts={"native": Path("/clang")})
        with mock.patch.object(data, "execute", execute):
            found = data.minimize(checker, result(row, "interpreter", "disagreement"))
        self.assertEqual((found["inputs"], found["steps"]), ((-3, 42), [7]))
        self.assertEqual(
            found["probe_outcomes"],
            dict(
                timeout=1,
                unknown=1,
                other_disagreement=1,
                unsupported=1,
                rejected=1,
                malformed=1,
                disagreement=1,
                agreed=9,
            ),
        )
        self.assertEqual((found["probes"], found["budget_exhausted"]), (16, False))

    def test_backend_disagreement_stays_on_its_target(self):
        hosts = {"native": Path("/clang"), "wasm": Path("/node")}
        checker = SimpleNamespace(hosts=dict(hosts))

        def execute(narrowed, rows, predictor, *, representatives):
            (trial,) = rows
            self.assertEqual(narrowed.hosts, {"native": hosts["native"]})
            self.assertEqual(representatives, {"overlap"})
            if "b" not in trial.argument:
                return [result(trial, "interpreter", "disagreement")]
            return [
                result(trial, "interpreter", "agreed"),
                result(trial, "native", "disagreement"),
            ]

        row = data.BY_NAME["overlap"]
        with mock.patch.object(data, "execute", execute):
            found = data.minimize(checker, result(row, "native", "disagreement"))
        self.assertEqual(checker.hosts, hosts)
        self.assertEqual((found["inputs"], found["steps"]), (("ab",), [1, 2, 2]))
        self.assertEqual(
            found["probe_outcomes"], dict(interpreter_disagreement=3, disagreement=3)
        )
        self.assertEqual((found["probes"], found["budget_exhausted"]), (6, True))

    def test_replay_runs_only_regenerated_fixtures(self):
        ran = []

        def execute(checker, rows, predictor, *, representatives):
            ran.extend(rows)
            return [result(rows[0], "interpreter", "disagreement")]

        checker = SimpleNamespace(hosts={})
        row = data.BY_NAME["bytes"]
        with mock.patch.object(data, "execute", execute):
            item = data.reproduction(
                checker, result(row, "interpreter", "disagreement")
            )
            self.assertEqual((item["inputs"], item["steps"]), ([""], [0]))
            report = dict(schema=data.SCHEMA, rows=[item])
            ran.clear()
            self.assertEqual(data.replay(checker, report)["status"], "disagreement")
            self.assertEqual(ran, [data.rebuild(row, ("",))])
            ran.clear()
            for change in (
                dict(source=item["source"] + " "),
                dict(inputs=["a"]),
                dict(steps=[]),
                dict(steps=[99]),
                dict(steps=[-1]),
                dict(steps=[False]),
                dict(steps=[0] * (data.INTERPRETER_PROBES + 1)),
                dict(name="absent-case"),
                dict(target="native"),
            ):
                # The valid first row must not run when a later one is refused.
                hostile = dict(report, rows=[item, dict(item, **change)])
                with self.subTest(change=change), self.assertRaises(ValueError):
                    data.replay(checker, hostile)
            self.assertEqual(ran, [])


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def reduce(self, name, wrong):
        """Reduce a wrong encoding, then replay it wrong and repaired."""
        checker = data.ops.Checker(SPX)
        report = data.run(checker, [name], predictor=wrong)
        self.assertEqual(report["status"], "disagreement", report["rows"])
        # Replay what a saved report would contain.
        report = data.review.decode(data.review.encode(report))
        again = data.replay(checker, report, predictor=wrong)
        self.assertEqual(again["status"], "disagreement", again)
        repaired = data.replay(checker, report)
        self.assertEqual(repaired["status"], "agreed", repaired)
        (row,) = report["rows"]
        self.assertEqual(row["target"], "interpreter")
        return row

    def test_wrong_text_length_is_minimized(self):
        def characters(row, nodes):
            data.predict(row, nodes)
            return value(len(row.argument))

        row = self.reduce("bytes", characters)
        self.assertEqual(row["inputs"], ["é"])
        self.assertEqual((row["expected"], row["actual"]), (value(1), value(2)))
        self.assertEqual(
            row["original"],
            dict(inputs=["é🦀"], expected=value(2), actual=value(6)),
        )
        self.assertEqual(row["probe_outcomes"], dict(agreed=2, disagreement=1))

    def test_wrong_vector_and_map_values_are_minimized(self):
        def wrong(row, nodes):
            actual = data.predict(row, nodes)
            # A predicted fault has no value and makes the probe unsupported.
            return dict(actual, value=actual["value"] + 1)

        row = self.reduce("last", wrong)
        self.assertEqual((row["inputs"], row["actual"]), ([0, 0], value(0)))
        self.assertEqual(row["probe_outcomes"], dict(unsupported=4, disagreement=2))
        for name, keys in (("int-update", [0, 1, 4]), ("text-update", ["a", ""])):
            with self.subTest(name=name):
                row = self.reduce(name, wrong)
                self.assertEqual(row["inputs"][: len(keys)], keys)
                self.assertEqual(row["inputs"][3:], [0, 0, 0])
                self.assertEqual(row["actual"], value(0))

    def test_incorrect_encoding_has_standalone_replay(self):
        def wrong(row, nodes):
            actual = data.predict(row, nodes)
            return dict(actual, value=actual["value"] + 1)

        checker = data.ops.Checker(SPX)
        report = data.run(checker, ["bytes"], predictor=wrong)
        self.assertEqual(report["status"], "disagreement")
        (row,) = report["rows"]
        self.assertEqual(row["original"]["actual"], value(6))
        self.assertEqual(row["original"]["inputs"], ["é🦀"])
        self.assertEqual((row["inputs"], row["actual"]), ([""], value(0)))
        self.assertEqual(row["function"], "data.case.bytes")
        self.assertIn('let t = "";', row["source"])
        self.assertEqual(data.run(checker, [row["name"]])["status"], "selection_agreed")

    def test_same_status_wrong_site_disagrees(self):
        def wrong(row, nodes):
            actual = data.predict(row, nodes)
            return dict(actual, column=row.render().rindex("string_slice(") + 1)

        checker = data.ops.Checker(SPX)
        report = data.run(checker, ["slice-twice"], predictor=wrong)
        self.assertEqual(report["status"], "disagreement")
        (record,) = report["rows"]
        line = record["source"].splitlines()[1]
        status = data.backends.failed("semaprax.text.v1", 1)
        self.assertEqual(
            record["actual"], dict(status, column=line.index("string_slice(") + 1)
        )
        self.assertEqual(
            record["expected"], dict(status, column=line.rindex("string_slice(") + 1)
        )

    def test_slice_fault_order_and_lazy_skip(self):
        report = data.run(data.ops.Checker(SPX), ["slice-twice", "slice-lazy-second"])
        self.assertEqual(report["status"], "selection_agreed", report["rows"])
        by_name = {row["name"]: row for row in report["rows"]}
        for name, position in (
            ("slice-twice", "index"),
            ("slice-lazy-second", "rindex"),
        ):
            case = next(row for row in data.CASES if row.name == name)
            column = getattr(case.render(), position)("string_slice(") + 1
            self.assertEqual(by_name[name]["actual"]["column"], column)

    def test_checked_data_operations(self):
        hosts = {
            key: Path(os.environ[var])
            for key, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = data.run(data.ops.Checker(SPX, hosts=hosts))
        self.assertEqual(
            report["status"],
            "agreed",
            [row for row in report["rows"] if row["status"] != "agreed"],
        )
        self.assertEqual(
            report["totals"]["agreed"],
            len(data.CASES) + len(data.REPRESENTATIVES) * len(hosts),
        )


if __name__ == "__main__":
    unittest.main()
