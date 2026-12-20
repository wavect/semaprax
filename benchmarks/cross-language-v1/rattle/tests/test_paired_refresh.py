"""Recount archived pairs and exercise refusals independently of either binary."""

from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest

from rattle.common import EvidenceError, load
from rattle.paired_refresh import matched, verify


class PairedRefreshTests(unittest.TestCase):
    def setUp(self):
        self.data = load(Path(__file__).resolve().parents[1] / "local-paired-refresh.json")[0]

    def test_summary_from_raw_pairs(self):
        verify(self.data)
        for case in self.data["cases"]:
            for arm in ("baseline", "candidate"):
                times = sorted(row[arm] for row in case["rows"])
                stats = case["summary"][arm]
                self.assertEqual(
                    (stats["n"], stats["p50_us"], stats["p95_us"]), (30, times[14], times[28])
                )

    def test_incomplete_or_relabelled_trials(self):
        for mutate in (
            lambda c: c["rows"].pop(),
            lambda c: c["rows"][1].update(first="baseline"),
            lambda c: c["rows"][0].update(index=False),
            lambda c: c.update(warmup=c["rows"][0]),
            lambda c: c["rows"][0].update(candidate=True),
            lambda c: c["rows"][0].update(workspace=c["refused"]["workspace"]),
            lambda c: c["summary"]["candidate"].update(p95_us=1),
            lambda c: c["summary"].update(candidate_faster=999),
        ):
            data = deepcopy(self.data)
            mutate(data["cases"][1])
            with self.assertRaises(EvidenceError):
                verify(data)

    def test_whole_reply_is_compared_even_when_json_would_match(self):
        baseline = SimpleNamespace(last_frame=b'{"id":1}\n')
        candidate = SimpleNamespace(last_frame=b'{"id": 1}\n')
        with self.assertRaisesRegex(EvidenceError, "different_service_bytes"):
            matched(dict(baseline=baseline, candidate=candidate))

    def test_scalar_run_replays_prior_inputs_and_token_controls(self):
        root = Path(__file__).resolve().parents[1]
        followup = load(root / "local-paired-scalar-refresh.json")[0]
        tokens = load(root / "local-edit-tokens.json")[0]
        verify(followup)
        self.assertEqual(
            self.data["compiler_sha256"]["candidate"], followup["compiler_sha256"]["baseline"]
        )
        self.assertEqual(tokens["compiler_sha256"], followup["compiler_sha256"]["candidate"])
        for old, new, cost in zip(self.data["cases"], followup["cases"], tokens["cases"], strict=True):
            self.assertEqual(new["callers"], cost["callers"])
            self.assertEqual(old["open_reply"], new["open_reply"])
            self.assertEqual(new["open_reply"], cost["opening_sha256"])
            for index, key in enumerate(("refused", "warmup")):
                self.assertEqual(new[key]["reply"], cost["events"][index]["response"]["sha256"])
            previous = [old["refused"], old["warmup"], *old["rows"]]
            current = [new["refused"], new["warmup"], *new["rows"]]
            for a, b in zip(previous, current, strict=True):
                for key in ("source", "workspace", "reply"):
                    self.assertEqual(a[key], b[key])
            for arm in ("baseline", "candidate"):
                times = sorted(row[arm] for row in new["rows"])
                stats = new["summary"][arm]
                self.assertEqual(
                    (stats["n"], stats["p50_us"], stats["p95_us"]), (30, times[14], times[28])
                )
                self.assertEqual(stats["goal_100ms_met"], f"{sum(x <= 100_000 for x in times)}/30")
