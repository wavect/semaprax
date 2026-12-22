"""Negative controls for the local comparison, with no external processes."""

import copy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_archive as audit
from verify_archive import c, live, drafts


class Study(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.enc = c.encoders()
        cls.evidence = audit.archive()

    def test_exact_capture(self):
        audit.audit(self.evidence, self.enc)
        self.assertEqual(len(live.sources()), 20)
        self.assertEqual(sum("thera" in p for _, _, p in live.sources()), 12)

    def test_missing_and_changed_cases(self):
        for key in ("fields_yx", "clip-edited", "lazy_or"):
            data = copy.deepcopy(self.evidence)
            del data["observed"]["cases"][key]
            with self.assertRaisesRegex(ValueError, "inventory"):
                audit.audit(data, self.enc)
        with patch.object(c, "programs", return_value=live.sources()[:-1]):
            with self.assertRaisesRegex(ValueError, "fixture drift"):
                live.sources()

    def test_consensus_cannot_override_oracle(self):
        for key, wrong in [
            ("fields_yx", 112),
            ("first_pre", "ensures"),
            ("first_post", "requires"),
            ("lazy_and", 9),
        ]:
            data = copy.deepcopy(self.evidence)
            for lane in data["observed"]["cases"][key]["spx"]["lanes"].values():
                lane["outcome"] = c.expected(wrong)
            with self.assertRaisesRegex(ValueError, "expectation"):
                audit.audit(data, self.enc)

    def test_incomplete_or_disagreeing_lanes(self):
        for broken in (
            {"status": "unavailable"},
            {"status": "observed", "outcome": {"returned": "0"}},
        ):
            lanes = copy.deepcopy(
                self.evidence["observed"]["cases"]["clip"]["spx"]["lanes"]
            )
            lanes["wasm"] = broken
            with self.assertRaises(ValueError):
                c.agree(lanes, 21)

    def test_receipt_mutations(self):
        for path, value in [
            (("observed", "tools", "frontend"), "other"),
            (("observed", "cases", "clip", "thera", "stdout"), "22\n"),
            (
                ("observed", "cases", "clip", "spx", "lanes", "native", "artifact"),
                "stale",
            ),
            (("observed", "cases", "gcd", "source", "thera", "bytes"), 0),
            (("drafts", "cases", "clip", "draft", "cl100k_base"), 1),
            (("library", "inputs", "compiler"), "other"),
            (("library", "cases", 0, "ids"), []),
            (("observed", "totals", "original", "thera", "o200k_base"), 0),
        ]:
            with self.subTest(path=path):
                data = copy.deepcopy(self.evidence)
                target = data
                for item in path[:-1]:
                    target = target[item]
                target[path[-1]] = value
                with self.assertRaises(ValueError):
                    audit.audit(data, self.enc)

    def test_all_edits_change_results_and_only_one_call_site(self):
        for key, (a, b, x, y) in c.PAIRS.items():
            raw = {k: p for k, _, p in live.sources()}
            self.assertNotEqual(x, y)
            for lang in ("thera", "spx"):
                original = raw[key][lang]
                self.assertEqual(original.count(a.encode()), 1)
                self.assertEqual(
                    original.replace(a.encode(), b.encode()), raw[key + "-edited"][lang]
                )
            text = drafts.draft(raw[key]["spx"])
            self.assertTrue(text.startswith(b"probe app\nfn "))
            self.assertNotIn(b"@id", text)

    def test_wrong_field_order_and_identity(self):
        entry = {
            "id": "app.main",
            "kind": "function",
            "persistent": True,
            "name": "main",
            "params": [],
            "return_type_id": "i64",
            "body": {
                "statements": [
                    {},
                    {"value": {"fields": [{"field": "app.y"}, {"field": "app.x"}]}},
                ]
            },
        }
        graph = {"revision": "r", "view": {"kind": "module"}, "nodes": [entry]}
        self.assertEqual(live.graph_entry(live.encode(graph), "r", "fields_yx"), entry)
        with self.assertRaisesRegex(ValueError, "written field order"):
            live.graph_entry(live.encode(graph), "r", "fields_xy")
        entry["persistent"] = False
        with self.assertRaisesRegex(ValueError, "wrong entry"):
            live.graph_entry(live.encode(graph), "r", "fields_yx")
