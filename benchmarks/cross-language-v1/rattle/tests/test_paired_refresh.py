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
                self.assertEqual((stats["n"], stats["p50_us"], stats["p95_us"]), (30, times[14], times[28]))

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
