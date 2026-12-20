"""Synthetic controls for cost fixtures and exact independently checked wires."""

import copy
import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "navigation_costs", Path(__file__).with_name("costs.py")
)
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)


class CostTests(unittest.TestCase):
    def wires(self, padding):
        source = c.fixture(padding)
        sites = c.expected(source, padding)
        doc = {
            "schema": "semaprax.editor-buffer.v1",
            "operation": "symbols",
            "source_sha256": c.m.sha(source),
            "projection": sites,
        }
        raw = json.dumps(doc, separators=(",", ":")).encode() + b"\n"
        compact = c.neighborhood.encode(source, sites, "probe.score", 4 << 20)
        return source, doc, raw, compact

    def test_exact_paired_inventories(self):
        for count in (0, 32):
            source, doc, raw, compact = self.wires(count)
            self.assertEqual(len(doc["projection"]["functions"]), count + 2)
            self.assertEqual(len(doc["projection"]["calls"]), 2)
            self.assertEqual(c.validate(source, count, raw, compact), doc["projection"])
        with self.assertRaises(ValueError):
            c.fixture(True)

    def test_wrong_digest_location_or_missing_call_rejected(self):
        source, doc, raw, compact = self.wires(0)
        for mutate in ("digest", "location", "missing", "compact"):
            bad = copy.deepcopy(doc)
            output = compact
            if mutate == "digest":
                bad["source_sha256"] = "sha256:bad"
            if mutate == "location":
                bad["projection"]["functions"][0]["start"] += 1
            if mutate == "missing":
                bad["projection"]["calls"].pop()
            if mutate == "compact":
                value = json.loads(compact)
                value[3].pop()
                output = json.dumps(value).encode() + b"\n"
            with self.assertRaises(ValueError):
                c.validate(source, 0, json.dumps(bad).encode() + b"\n", output)
        with self.assertRaises(ValueError):
            c.validate(source, 0, raw.rstrip(b"\n"), compact)


if __name__ == "__main__":
    unittest.main()
