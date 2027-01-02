"""Offline controls for the report boundary; no toolchain is invoked."""
import importlib.util
import json
from pathlib import Path
import unittest

path = Path(__file__).with_name("compare.py")
spec = importlib.util.spec_from_file_location("matched_proofs", path)
compare = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compare)


def run(report, code=0):
    return {"exit": code, "stdout": json.dumps(report).encode(), "stderr": b"",
            "wall_ns": 1, "sampled_tree_peak_kib": None, "leader_wait4_peak_kib": 1}


class Boundary(unittest.TestCase):
    def test_paired_fixtures_have_distinct_contracts_and_same_body(self):
        fixtures = compare.sources()
        self.assertEqual(set(fixtures), {"exact", "false", "weak"})
        for spx, ail in fixtures.values():
            self.assertEqual(spx.count(b"    d.count * d.count\n"), 1)
            self.assertEqual(ail.count(b"{ d.count * d.count }"), 1)
        self.assertEqual(len({spx for spx, _ in fixtures.values()}), 3)
        self.assertEqual(len({ail for _, ail in fixtures.values()}), 3)

    def test_partial_coverage_cannot_claim_a_proof(self):
        report = {"numeric_model": {"int_overflow": "checked"}, "obligations": 1,
                  "results": [], "verified": 1, "counterexample": 0,
                  "inconclusive": 0, "skipped": 0, "errors": 0, "outcome": "verified"}
        self.assertEqual(compare.ail_result(run(report), "verified")["category"], "incomplete")

    def test_semantically_refuted_report_needs_interpreter_replay(self):
        source = b"source"
        report = {"authority": "none", "source": compare.session.digest(source), "compiler": "hash",
                  "status": "refuted", "tools": {},
                  "analysis": {"functions": [{"id": "square.bounded", "status": "refuted",
                                               "witness": {"replay": {"mode": "not_replayed"}}}],
                               "templates": [], "scope": {"excluded": ["app.main"]}}}
        with self.assertRaises((ValueError, KeyError)):
            compare.spx_result(run(report, 3), source, "hash", "refuted")

    def test_only_the_expected_temporary_module_warning_is_allowed(self):
        target = Path("/private/tmp/unique/square.ail")
        data = run({"numeric_model": {"int_overflow": "checked"}, "obligations": 1,
                    "results": [{"function": "bounded"}], "verified": 1, "counterexample": 0,
                    "inconclusive": 0, "skipped": 0, "errors": 0, "outcome": "verified"})
        data["stderr"] = compare.module_warning(target)
        self.assertEqual(compare.ail_result(data, "verified", target)["category"], "verified")
        wrong = Path("/private/tmp/other/square.ail")
        self.assertEqual(compare.ail_result(data, "verified", wrong)["category"], "incomplete")
        data["stderr"] += b"other warning"
        self.assertEqual(compare.ail_result(data, "verified", target)["category"], "incomplete")

    def test_duplicate_source_anchor_fails_closed(self):
        with self.assertRaises(ValueError):
            compare.once(b"xx", b"x", b"y")


if __name__ == "__main__":
    unittest.main()
