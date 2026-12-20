"""Bounded replay checks including live independent before/after workers."""

import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import coordinate as c  # noqa: E402
import review  # noqa: E402


class Schedule(unittest.TestCase):
    def make(self):
        return c.Run(None, dict(key="B"), {})

    def test_dependency_and_selector_guards(self):
        run = self.make()
        self.assertEqual(run.state("before"), "ready")
        self.assertEqual(run.state("impact"), "blocked")
        for task in ("impact", "interface", "exec"):
            with self.assertRaises(ValueError):
                run.run(task)
        with self.assertRaises(ValueError):
            run.run("after", retry=True)
        for data in ([b"[]"] * 3, [b"x" * (c.LIMIT + 1)], [b"{}"]):
            with self.assertRaises(ValueError):
                run.join(data)

    def test_failure_blocks_dependents_but_allows_independent_work(self):
        run = self.make()
        with patch.object(
            c.Run,
            "compute",
            side_effect=[ValueError(), dict(output="ok"), dict(output="fixed")],
        ):
            run.run("before")
            self.assertEqual(run.receipt()[1], 4)
            self.assertEqual(run.state("impact"), "blocked")
            run.run("after")
            self.assertEqual(run.state("interface"), "blocked")
            run.run("before", retry=True)
            self.assertEqual(run.state("interface"), "ready")
            with self.assertRaises(ValueError):
                run.run("before", retry=True)

    def test_transient_failure_retried_and_success_replayed(self):
        failed = self.make()
        with patch.object(c.Run, "compute", side_effect=ValueError()):
            failed.run("before")
        run = self.make()
        with patch.object(
            c.Run, "compute", return_value=dict(output="actual")
        ) as probe:
            run.join([failed.receipt()[0]], "before")
            run.run("before", retry=True)
            self.assertEqual(probe.call_count, 1)
            replay = self.make()
            replay.join([run.receipt()[0]])
            self.assertEqual(replay.jobs, run.jobs)
            self.assertEqual(probe.call_count, 2)

    def test_repeated_failure_and_conflicting_jobs(self):
        run = self.make()
        with patch.object(c.Run, "compute", side_effect=ValueError()):
            run.run("after")
            once = run.receipt()[0]
            run.run("after", retry=True)
            with self.assertRaisesRegex(ValueError, "retry limit"):
                run.run("after", retry=True)
            with self.assertRaisesRegex(ValueError, "conflicting observations"):
                self.make().join([once, run.receipt()[0]])

    def test_duplicate_keys_and_fabricated_results(self):
        run = self.make()
        wire = run.receipt()[0]
        fake = json.loads(wire)
        fake["state"] = "complete"
        for data in [
            wire.replace(b"{", b'{"authority":"none",', 1),
            review.encode(fake),
            wire + b" ",
        ]:
            with self.assertRaisesRegex(ValueError, "replay"):
                self.make().join([data])

    def test_drift_after_task(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source = root / "source"
            source.write_bytes(b"x")

            def change(_):
                source.write_bytes(b"y")
                return dict(output="x")

            with (
                patch.object(c.Run, "compute", side_effect=change),
                self.assertRaisesRegex(ValueError, "drift"),
            ):
                c.coordinate(source, source, source, "f", "f", root, step="before")

    @unittest.skipUnless(os.getenv("SPX"), "SPX required")
    def test_live_workers_replay_and_join(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            args = (
                Path(os.environ["SPX"]),
                HERE / "smt_old.spx",
                HERE / "smt_new.spx",
                "rates.rate",
                "rates.rate",
                root,
            )
            plans = []
            for name in c.SIDES:
                wire, status = c.coordinate(*args, step=name)
                self.assertEqual(status, 3)
                path = root / name
                path.write_bytes(wire)
                plans.append(path)
            outputs = []
            for name in ("interface", "impact"):
                wire, status = c.coordinate(*args, receipts=plans, step=name)
                self.assertEqual(status, 3)
                path = root / name
                path.write_bytes(wire)
                outputs.append(path)
            combined, status = c.coordinate(*args, receipts=outputs)
            self.assertEqual(status, 0)
            self.assertEqual(c.coordinate(*args, drain=True), (combined, 0))
            report = json.loads(combined)
            for k in ("interface", "impact"):
                self.assertEqual(report["jobs"][k]["changes"], 1)
                self.assertTrue(report["jobs"][k]["selected"])
            with self.assertRaisesRegex(ValueError, "stale"):
                c.coordinate(*args[:4], "app.main", root, receipts=outputs)
            plans[0].write_bytes(plans[0].read_bytes().replace(b'"done"', b'"ready"'))
            with self.assertRaisesRegex(ValueError, "replay"):
                c.coordinate(*args, receipts=plans)
