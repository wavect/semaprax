"""Cross-check archived service calls with no compiler or tokenizer dependency."""

from copy import deepcopy
import json
from pathlib import Path
import unittest

from . import _support  # noqa: F401
from rattle.brief_refresh import CONTROL, EVENTS, costs, totals, verify_calls
from rattle.common import EvidenceError, parse, sha256


class BriefRefreshTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = parse((Path(__file__).resolve().parents[1] / "local-brief-refresh.json").read_bytes())
        cls.controls = parse(CONTROL.read_bytes())["cases"]

    def test_exact_results_and_costs(self):
        self.assertEqual(self.data["control_sha256"], sha256(CONTROL.read_bytes()))
        self.assertEqual([case["callers"] for case in self.data["cases"]], [1, 100])
        for case, control in zip(self.data["cases"], self.controls, strict=True):
            calls = case["calls"]
            verify_calls(calls, control)
            self.assertEqual(costs(calls, ByteCounter())["bytes"], case["costs"]["bytes"])
            for name, rows in case["costs"].items():
                self.assertEqual(totals(rows), case["totals"][name])
                for event in ("valid", "recovery"):
                    self.assertLess(sum(rows[event]["brief"]), sum(rows[event]["full"]))
                    self.assertGreater(
                        sum(rows[event]["brief"]) + sum(rows[event]["lookup"]), sum(rows[event]["full"])
                    )

    def test_disagreeing_status_receipt_and_diagnostic_are_rejected(self):
        for event, arm, mutate in (
            ("open", "brief", lambda r: r["result"].update(opened=1)),
            ("malformed", "brief", lambda r: r["error"]["data"].update(diagnostics=[])),
            ("valid", "brief", lambda r: r["result"].update(generation_reused=0)),
            ("valid", "brief", lambda r: r["result"].update(authority=True)),
            ("valid", "status", lambda r: r["result"].update(last_receipt_digest=None)),
            ("stale", "brief", lambda r: r.update(id=True)),
            ("recovery", "lookup", lambda r: r["result"]["payload"]["value"].update(changed_sources=[])),
        ):
            calls = deepcopy(self.data["cases"][0]["calls"])
            row = calls[event][arm]
            value = json.loads(row["response"])
            mutate(value)
            row["response"] = json.dumps(value, separators=(",", ":")) + "\n"
            with self.subTest(event=event, arm=arm), self.assertRaises(EvidenceError):
                verify_calls(calls, self.controls[0])

    def test_lookup_cost_uses_inclusive_integer_break_even(self):
        for saved, limit in [(120, 60), (119, 59), (121, 60)]:
            rows = {
                key: dict(full=[100, 100 + saved], brief=[100, 100], lookup=[80, 120], status=[20, 30])
                for key in EVENTS
            }
            self.assertEqual(totals(rows)["break_even_per_100"], limit)
            self.assertLessEqual(limit * 200, 100 * saved)
            self.assertGreater((limit + 1) * 200, 100 * saved)

    def test_absent_evidence_and_unexpected_calls_fail(self):
        for field in ("status", "lookup"):
            calls = deepcopy(self.data["cases"][0]["calls"])
            del calls["valid"][field]
            with self.assertRaises(EvidenceError):
                verify_calls(calls, self.controls[0])
        calls = deepcopy(self.data["cases"][0]["calls"])
        calls["extra"] = calls["valid"]
        with self.assertRaises(EvidenceError):
            verify_calls(calls, self.controls[0])


class ByteCounter:
    def count(self, data, name):
        return len(data)
