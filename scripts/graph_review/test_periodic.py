"""Live checked graphs and the independent periodic model."""

import json
import os
from pathlib import Path
import unittest

import periodic

HERE = Path(__file__).resolve().parent
CALENDAR = HERE.parents[1] / "benchmarks/cross-language-v1/ailang/calendar/calendar.spx"
LEAP = "date.leap"
DAYS = "date.days"
BODY = b"y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)"


@unittest.skipUnless(os.getenv("SPX"), "set SPX to an absolute compiler")
class Periodic(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.compiler = Path(os.environ["SPX"])
        cls.source = CALENDAR.read_bytes()
        wire, _ = periodic.review.compile_snapshot(cls.compiler, cls.source)
        cls.nodes = {n["id"]: n for n in json.loads(wire)["nodes"]}

    def test_calendar_all_classes(self):
        verdict = periodic.model(self.nodes[LEAP], self.nodes[DAYS])
        self.assertEqual(verdict["status"], "all_classes_checked")
        self.assertEqual(verdict["period"], 400)
        self.assertEqual(verdict["predicate_classes"], 400)
        self.assertEqual(verdict["consumer_classes"], 4800)
        self.assertEqual(verdict["interval"], [1, 12])
        self.assertEqual(periodic.model(self.nodes[LEAP])["consumer_classes"], 0)

    def test_invalid_profiles_are_refused(self):
        for old, new in [
            (b"y % 4 == 0", b"y % 4 == 1"),
            (b"y % 4 == 0", b"y > 0"),
            (b"y % 4 == 0", b"y % 0 == 0"),
            (b"y % 4 == 0", b"y % 5003 == 0"),
            (b"m >= 1", b"m >= 13"),
            (b"result >= 28 && result <= 31", b"m > 0"),
            (b"if leap(y)", b"if leap(y + 1)"),
            (b"else { 31 }", b"else { y }"),
        ]:
            with self.subTest(new=new), self.assertRaises(ValueError):
                self.assertIn(old, self.source)
                periodic.analyze(
                    self.compiler, self.source.replace(old, new), LEAP, DAYS
                )

    def test_period_changes_with_literal(self):
        report = periodic.analyze(
            self.compiler, self.source.replace(b"400", b"800"), LEAP, DAYS
        )
        self.assertEqual(report["measurement"]["period"], 800)
        self.assertEqual(report["measurement"]["consumer_classes"], 9600)

    def test_replay_predicate_and_consumer_failures(self):
        for original, bad, target, args in [
            (BODY, b"y % 4 == 0", LEAP, ["100"]),
            (b"{ 29 }", b"{ 32 }", DAYS, ["2", "0"]),
        ]:
            source = self.source.replace(original, bad)
            self.assertNotEqual(source, self.source)
            finding = periodic.analyze(self.compiler, source, LEAP, DAYS)["measurement"]
            self.assertEqual(finding["target"], target)
            self.assertEqual(finding["arguments"], args)
            self.assertEqual(
                finding["interpreter"]["outcome"], periodic.regression.POST
            )

    def test_negative_year_remainders_use_only_zero_equivalence(self):
        fn = periodic.Fragment(self.nodes[LEAP])
        for y in [-(1 << 63), -401, -400, -100, -4, -1, 0, 1, (1 << 63) - 1]:
            actual, ok = fn.evaluate(y)
            self.assertTrue(ok)
            self.assertEqual(actual, y % 4 == 0 and (y % 100 != 0 or y % 400 == 0))
            self.assertEqual(fn.evaluate(y % 400), (actual, ok))
