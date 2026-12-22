"""Offline drift checks and independent token recount with cached vocabularies."""

from copy import deepcopy
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "equality_release", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
audit = m.module("equality_audit", "audit.py")


class EqualityRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = (m.ROOT / "local.json").read_bytes()
        cls.doc = audit.verify(cls.raw)
        cls.cases = cls.doc["cases"]

    def test_receipt(self):
        self.assertEqual(self.raw, m.runner.encode(self.doc))
        self.assertEqual(self.doc["schema"], "semaprax.ailang-equality.v1")
        self.assertEqual(self.doc["revision"], m.runner.RELEASE)
        self.assertEqual(self.doc["binary"], m.runner.BINARY)
        self.assertEqual(self.doc["sourcePins"], m.PINS)
        self.assertEqual(self.doc["tokenizer"], m.tiktoken.__version__)
        self.assertIn(m.runner.RELEASE, self.doc["version"]["stdout"])
        self.assertEqual(set(self.doc["summary"]), audit.MODES)
        self.assertEqual(
            m.MODES,
            {
                "default": (),
                "bytecode": ("--bytecode",),
                "strict": ("--bytecode", "--strict-bytecode"),
            },
        )
        self.assertEqual(len({case["name"] for case in self.cases}), 40)
        for mode in audit.MODES:
            summary = m.summary(self.cases, mode)
            self.assertEqual(summary, self.doc["summary"][mode])
            self.assertEqual(
                (summary["equal"], summary["unequal"], summary["decodeErrors"]),
                (15, 20, 1),
            )
            self.assertEqual(len(summary["disagreements"]), 15)
            self.assertEqual(summary["controlsDecoded"], 2)

    def test_fail_closed(self):
        for mutate in (
            lambda rows: rows.pop(),
            lambda rows: rows.append(rows[0]),
            lambda rows: rows.reverse(),
            lambda rows: rows.__setitem__(1, rows[0]),
            lambda rows: rows[1].update(left="1.0", right="1"),
            lambda rows: rows[1].update(expected=False),
            lambda rows: rows[0].update(expected=1),
            lambda rows: rows[0].update(source=""),
            lambda rows: rows[0]["runs"].pop("strict"),
            lambda rows: rows[0]["runs"].update(extra={}),
            lambda rows: rows[0]["runs"]["bytecode"].update(stderr="warning"),
            lambda rows: rows[0]["runs"]["strict"].update(exit=1),
            lambda rows: rows[1]["runs"]["default"].update(equal=True),
            lambda rows: rows[-4]["runs"]["default"].update(decodeError="right"),
        ):
            with self.subTest(line=mutate.__code__.co_firstlineno):
                rows = deepcopy(self.cases)
                mutate(rows)
                with self.assertRaises(ValueError):
                    audit.validate(rows)
        # Even concerted, internally consistent drift across modes must fail.
        rows = deepcopy(self.cases)
        for row in rows[1]["runs"].values():
            row.update(equal=True, stdout=row["stdout"].replace("false", "true"))
        with self.assertRaises(ValueError):
            audit.validate(rows)
        for bad in (self.raw + b" ", self.raw.replace(b"JInt(1)", b"JInt(2)")):
            with self.assertRaises(ValueError):
                audit.verify(bad)

    def test_observer_and_tokens(self):
        enc = m.encodings()

        def verify(text, cost):
            expected = {"bytes": len(text.encode())}
            expected.update({k: len(v.encode(text)) for k, v in enc.items()})
            self.assertEqual(cost, expected)

        version = self.doc["version"]
        verify(version["stdout"], version["responseCost"])
        for case in self.cases:
            verify(case["source"], case["sourceCost"])
            for row in case["runs"].values():
                verify(row["stdout"], row["responseCost"])
                for key, value in m.observe(row).items():
                    self.assertEqual(row[key], value)
        error = self.cases[-4]["runs"]["strict"]
        for invalid in (
            dict(error, exit=1),
            dict(error, stderr="fatal"),
            dict(error, stdout=error["stdout"] + "false\n"),
            dict(error, stdout='Err(("other", "decode error"))\n'),
            dict(error, stdout="Ok(false)\n"),
        ):
            with self.assertRaises(ValueError):
                m.observe(invalid)

    def test_decoder_controls(self):
        observations = {
            case["name"]: case["runs"]["default"]["stdout"] for case in self.cases
        }
        self.assertEqual(
            observations["integer-decimal"], "Ok((false, JInt(1), JNumber(1.0)))\n"
        )
        self.assertEqual(
            observations["decimal-alias"].count("JNumber(9007199254740992.0)"), 2
        )
        self.assertIn("JInt(9007199254740993)", observations["distinct-integers"])
        self.assertEqual(
            observations["lone-surrogate"], 'Ok((true, JString("�"), JString("�")))\n'
        )
        self.assertEqual(observations["duplicate-key"].count('key: "a"'), 3)
        self.assertIn(r'JString("e\u{301}")', observations["combining-mark"])

    def test_published_totals(self):
        def total(costs):
            return tuple(
                sum(cost[field] for cost in costs)
                for field in ("bytes", "o200k_base", "cl100k_base")
            )

        valid = [case for case in self.cases if case["expected"] is not None]
        controls = [case for case in self.cases if case["expected"] is None]
        for rows, source, reply in (
            (valid, (10977, 3560, 3542), (2751, 1102, 1104)),
            (controls, (1202, 382, 379), (297, 93, 93)),
            (self.cases, (12179, 3942, 3921), (3048, 1195, 1197)),
        ):
            self.assertEqual(total([row["sourceCost"] for row in rows]), source)
            for mode in audit.MODES:
                self.assertEqual(
                    total([row["runs"][mode]["responseCost"] for row in rows]), reply
                )
