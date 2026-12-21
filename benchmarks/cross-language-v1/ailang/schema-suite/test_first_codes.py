"""Reconcile the indexed-validator capture with the independent reference corpus."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import first_codes as check  # noqa: E402


class Compatibility(unittest.TestCase):
    def test_inventory_and_new_layout(self):
        raw = (HERE / "local-annotations.json").read_bytes()
        baseline = check.corpus.check(raw)
        g = check.suite.g
        codes = {}
        for key, group in check.corpus.groups():
            schema, _ = check.suite.inputs(group)
            old = g.Generator(g.Schema(schema, annotations=True))
            new = g.Generator(g.Schema(schema, diagnostics=True))
            self.assertNotIn(b"schema.generated.diagnose", old.source())
            self.assertIn(b"schema.generated.diagnose", new.source())
            self.assertEqual(old.rows, new.rows, key)
            codes[key] = baseline["groups"][key]["codes"]
        expected = dict(
            profile="semaprax.schema.v5",
            revision=check.suite.REVISION,
            baseline=g.digest(raw),
            groups=75,
            documents=205,
            codes=g.digest(g.encode(codes)),
        )
        self.assertEqual(
            g.encode(expected), (HERE / "local-first-codes.json").read_bytes()
        )

    def test_incomplete_or_different_codes_stop_replay(self):
        for codes in ([], [1, 1], [3, 0]):
            with (
                self.subTest(codes=codes),
                patch.object(check.suite, "execute", return_value=codes) as call,
            ):
                with self.assertRaises(ValueError):
                    check.replay(None, None)
                self.assertTrue(call.call_args.kwargs["diagnostics"])


if __name__ == "__main__":
    unittest.main()
