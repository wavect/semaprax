"""Cross-check measured transfers against the retained IX histories."""

import copy
import importlib.util
import json
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("transfer", HERE / "measure.py")
t = importlib.util.module_from_spec(spec)
spec.loader.exec_module(t)


class TransferControls(unittest.TestCase):
    def setUp(self):
        self.prior = json.loads((HERE.parent / "rename/local.json").read_bytes())

    def test_exact_coverage(self):
        rows = self.prior["rows"]
        t.ordered(rows)
        for malformed in (rows[:-1], rows[::-1], rows + rows[:1]):
            with self.assertRaises(ValueError):
                t.ordered(malformed)

    def test_candidate_reply_and_diagnostic_controls(self):
        row = self.prior["rows"][-1]
        t.match(row, row)
        for key in ("raw", "simultaneous", "resident", "replies", "full_replies"):
            edited = copy.deepcopy(row)
            target = edited[key][0 if key == "resident" else 2]
            target["sha256"] = t.m.sha(b"changed")
            with self.assertRaises(ValueError):
                t.match(row, edited)
            with self.assertRaises(ValueError):
                t.match(row, {**row, key: row[key][:-1]})

    def test_examples_are_pinned(self):
        manifest = json.loads((HERE / "examples.json").read_bytes())
        with self.assertRaises(ValueError):
            t.samples(None, {})
        manifest[min(manifest)] = t.m.sha(b"stale")
        with self.assertRaisesRegex(ValueError, "example drift"):
            t.samples(None, manifest)

    def test_reconstructed_rename_drift(self):
        for lang in ("ailang", "semaprax"):
            states, plan, _ = t.r.history(lang, 32)
            for i in range(len(states)):
                bad = states.copy()
                bad[i] += b" "
                with self.assertRaises(ValueError):
                    t.r.checked_frames(bad, plan)

    def test_call_order_and_semantics_of_repeated_measurements(self):
        feedback = t.r.module("feedback", HERE.parent / "feedback/measure.py")

        def verify(name):
            report = json.loads((HERE.parent / "feedback" / name).read_bytes())
            wall = report.pop("wall_ns")
            medians = report.pop("median_prefix_ns")
            crossover = report.pop("first_lower_prefix")
            self.assertEqual(set(wall), {"ailang", "brief", "full"})
            self.assertEqual(
                {k: feedback.summaries(v) for k, v in wall.items()}, medians
            )
            for mode in ("full", "brief"):
                first = next(
                    (
                        n
                        for n in feedback.PREFIXES
                        if medians[mode][str(n)] < medians["ailang"][str(n)]
                    ),
                    None,
                )
                self.assertEqual(crossover[mode], first)
            for lang in ("ailang", "semaprax"):
                states, frames = feedback.history(lang)
                self.assertEqual(
                    report["source_sha256"][lang], [t.m.sha(s) for s in states]
                )
                if lang == "semaprax":
                    self.assertEqual(
                        report["frame_sha256"], [t.m.sha(s) for s in frames]
                    )
            return report

        self.assertEqual(verify("local.json"), verify("replay.json"))
