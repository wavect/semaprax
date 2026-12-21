"""Offline checks for the exact release capture and independent integer oracle."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m  # noqa: E402

PIN = "e17cf0d561e4e93af7da1cd041435d92d58a3bf1e82d702e29349bfcbf11b6c3"
FILE = m.ROOT / "local.json"


class IntegerReaders(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = json.loads(FILE.read_bytes())
        cls.enc = {key: m.tiktoken.get_encoding(key) for key in m.ENCODINGS}

    def test_receipt(self):
        self.assertEqual(m.pin(FILE), PIN)
        self.assertEqual(FILE.read_bytes(), m.encode(self.doc))
        self.assertEqual(self.doc["binary"], m.BINARY)
        self.assertEqual(self.doc["sourcePins"], m.PINS)
        self.assertEqual(self.doc["revision"], m.RELEASE)
        self.assertIn(m.RELEASE, self.doc["version"]["stdout"])
        for f, digest in self.doc["drivers"].items():
            self.assertEqual(m.pin(m.ROOT / f), digest)

    def test_complete_plan(self):
        planned = {
            stem + kind + order + suffix
            for kind in ("I64", "I32", "U32", "U16")
            for order in ("LE", "BE")
            for stem, suffix in (("read", ""), ("decode", ""), ("decode", "Strided"))
        }
        inventory = self.doc["inventory"]
        self.assertEqual(inventory["planned"], sorted(planned))
        self.assertEqual(set(self.doc["imports"]), planned | {m.SCALAR})
        self.assertEqual(set(inventory["registered"]), set(m.exported()))
        for name, record in self.doc["imports"].items():
            self.assertEqual(record["source"], m.source(name))
            self.assertEqual(record["cost"], m.costs(record["source"], self.enc))
            m.validate_check(name, record["result"])
            if name in inventory["registered"]:
                entry = inventory["registered"][name]
                self.assertEqual(entry["arity"], 4 if name.endswith("Strided") else 1)
                self.assertIn(name[6:11].lower(), entry["builtin"])

    def test_all_programs(self):
        cases = self.doc["cases"]
        self.assertEqual(len(cases), 28)
        for tag, name, data, layout in m.fixtures():
            record = cases[tag]
            self.assertEqual(record["source"], m.source(name, data, layout))
            self.assertEqual(record["cost"], m.costs(record["source"], self.enc))
            self.assertEqual(set(record["runs"]), {"default", "bytecode", "strict"})
            expected = m.reference(name, data, layout)
            for host, actual in record["runs"].items():
                self.assertEqual(
                    actual, dict(exit=0, stdout=expected, stderr=""), (tag, host)
                )

    def test_limits(self):
        for kind, numbers in (
            ("I64", [-(1 << 63), -1, 0, (1 << 63) - 1]),
            ("U32", [1 << 31, (1 << 32) - 1, 0, (1 << 31) - 1]),
        ):
            runs = self.doc["cases"][kind + "-bounds"]["runs"]
            self.assertEqual(runs["strict"]["stdout"], f"Ok(#{numbers})\n")
            self.assertEqual(
                self.doc["cases"][kind + "-column"]["runs"]["default"]["stdout"],
                f"Ok(#{numbers[:2]})\n",
            )
            for tag in ("empty", "end"):
                self.assertEqual(
                    self.doc["cases"][kind + "-" + tag]["runs"]["default"]["stdout"],
                    "Ok(#[])\n",
                )
            for tag in (
                "truncated",
                "overlap-empty",
                "past-empty",
                "huge-count",
                "huge-stride",
            ):
                self.assertTrue(
                    self.doc["cases"][kind + "-" + tag]["runs"]["default"][
                        "stdout"
                    ].startswith('Err("decode')
                )

    def test_fix_did_not_repair_call(self):
        original = self.doc["imports"][m.ABSENT]
        repair = self.doc["repair"]
        message = json.loads(original["result"]["stdout"])["errors"][0]
        self.assertEqual(message["edits"][0]["new_text"], "decodeF32LE")
        m.validate_fix(
            original["source"], repair["after"], repair["fix"], repair["recheck"]
        )
        with self.assertRaises(ValueError):
            m.validate_fix(
                original["source"], original["source"], repair["fix"], repair["recheck"]
            )
        with self.assertRaises(ValueError):
            m.validate_fix(
                original["source"], repair["after"], repair["fix"], original["result"]
            )

    def test_missing_import_requires_exact_diagnostic(self):
        invalid = self.doc["imports"][m.ABSENT]["result"]
        for row in (
            self.doc["imports"][m.SCALAR]["result"],
            dict(invalid, stdout=invalid["stdout"].replace("IMP010", "ERROR")),
            dict(invalid, exit=0),
        ):
            with self.assertRaises(ValueError):
                m.validate_check(m.ABSENT, row)


if __name__ == "__main__":
    unittest.main()
