"""Focused negative tests for the resource replay boundary."""

import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_total as t  # noqa: E402


class Resources(unittest.TestCase):
    def setUp(self):
        self.shared = {
            k: v
            for k, v in t.reference()["lean"]["axioms"].items()
            if not k.startswith("StackCase")
        }
        self.proof = json.loads(t.r.read(t.HERE / "receipt.json"))
        self.axioms = self.proof["lean"]["axioms"]

    def test_exact_coverage(self):
        cases = self.proof["cases"]
        self.assertEqual(set(cases), set(t.r.CASES))
        expected = list(self.shared) + t.GENERAL
        for i, name in enumerate(t.r.CASES):
            self.assertEqual(cases[name]["fuel"], 256)
            expected.extend(
                [f"ResourceCase{i}.room", f"ResourceCase{i}.matchesProduction"]
            )
            if cases[name]["ranked"]:
                expected.append(f"ResourceCase{i}.executes")
            expected.extend(
                f"ResourceCase{i}.{key}"
                for key in ("plainRoom", "plainWritten", "plainMatches")
            )
            if cases[name]["ranked"]:
                expected.append(f"ResourceCase{i}.plainExecutes")
        output = "".join(
            f"'{key}' depends on axioms: [{', '.join(self.axioms[key])}]\n"
            if self.axioms[key]
            else f"'{key}' does not depend on any axioms\n"
            for key in expected
        ).encode()
        self.assertEqual(t.audit(output, self.shared), self.axioms)
        for bad in (
            output.rsplit(b"\n", 2)[0],
            output + b"'extra' does not depend on any axioms\n",
            output + output,
            output.replace(b"propext", b"sorryAx", 1),
        ):
            with self.assertRaises(ValueError):
                t.audit(bad, self.shared)

    def test_axiom_change_in_parent(self):
        with patch.object(
            t.codec, "declarations", return_value=self.axioms | {"Kernel0.changed": []}
        ):
            with self.assertRaisesRegex(ValueError, "codec axiom drift"):
                t.audit(b"", self.shared | {"Kernel0.changed": ["propext"]})

    def test_old_or_changed_receipt(self):
        path = t.HERE / "receipt.json"
        current = t.r.read(path)
        self.assertEqual(t.serialize(self.proof, current, path), current)
        with self.assertRaisesRegex(ValueError, "stale receipt"):
            t.serialize(self.proof | {"extra": 0}, current, path)
        with patch.object(t.r, "read", return_value=current + b"\n"):
            with self.assertRaisesRegex(ValueError, "stale receipt"):
                t.serialize(self.proof, current, path)

    def test_changed_parent(self):
        with patch.object(t.r, "read", return_value=b"{}"):
            with self.assertRaisesRegex(ValueError, "codec receipt drift"):
                t.reference()

    def test_wrong_compiler_inputs(self):
        with patch.object(t.codec, "pins", return_value={}):
            with self.assertRaisesRegex(ValueError, "codec inputs changed"):
                t.pins(None, None)


if __name__ == "__main__":
    unittest.main()
