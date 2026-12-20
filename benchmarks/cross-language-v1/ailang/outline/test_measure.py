"""Controls for paired fixtures and exact outline name observations."""

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "outline", Path(__file__).with_name("measure.py")
)
o = importlib.util.module_from_spec(spec)
spec.loader.exec_module(o)


class Controls(unittest.TestCase):
    def test_paired_fixtures_rename_only_selected_function(self):
        for language in ("ailang", "semaprax"):
            first, second = o.fixtures(language)
            self.assertNotEqual(first, second)
            self.assertEqual(first.replace(b"score(", b"estimate("), second)
            for token in (
                b"Item",
                b"value",
                b"flag",
                b"Choice",
                b"Ready",
                b"Done",
                b"main",
            ):
                self.assertIn(token, first)

    def test_flat_and_nested_symbols_report_missing_exact_names(self):
        rows = [
            {
                "name": "Item",
                "kind": 23,
                "children": [{"name": "value", "kind": 8}, {"name": "flag", "kind": 8}],
            },
            {"name": "score", "kind": 12},
        ]
        observed = o.observation(rows, 0)
        self.assertEqual(observed["observed_names"], ["Item", "value", "flag", "score"])
        self.assertEqual(observed["matched"], 4)
        self.assertEqual(observed["misses"], ["Choice", "Ready", "Done", "main"])
        renamed = o.observation(rows, 1)
        self.assertIn("estimate", renamed["misses"])
        self.assertNotIn("score", renamed["hits"])
        for bad in (
            None,
            {},
            [None],
            [{"name": "", "kind": 12}],
            [{"name": "x", "kind": True}],
        ):
            with self.assertRaises(ValueError):
                o.observation(bad, 0)

    def test_diagnostics_require_matching_clean_snapshot(self):
        uri = "file:///probe.spx"
        message = {
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "version": 2, "diagnostics": []},
        }
        o.diagnostic(message, uri, 2, "semaprax")
        with self.assertRaises(ValueError):
            o.diagnostic(message, uri, 1, "semaprax")
        with self.assertRaises(ValueError):
            o.diagnostic(message, "file:///other.spx", 2, "semaprax")
        message["params"]["diagnostics"] = [{"severity": 1}]
        with self.assertRaises(ValueError):
            o.diagnostic(message, uri, 2, "semaprax")


if __name__ == "__main__":
    unittest.main()
