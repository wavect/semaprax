"""Offline rejection controls for the rotating speculative-edit benchmark."""

import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import fast_trial as trial


class FastControls(unittest.TestCase):
    def test_exact_workloads_in_both_languages(self):
        for case in ("distinct", "repeated"):
            groups = [trial.prior.sources(lang, case) for lang in ("semaprax", "vera")]
            reference = trial.reference()[case]
            trial.check_sources(reference, *groups)
            for i in range(2):
                bad = groups.copy()
                bad[i] = dict(reversed(groups[i].items()))
                with self.assertRaisesRegex(ValueError, "order"):
                    trial.check_sources(reference, *bad)
                bad[i] = dict(groups[i], spacing=b"drift")
                with self.assertRaisesRegex(ValueError, "source"):
                    trial.check_sources(reference, *bad)

    def test_all_replies_and_statuses_must_match(self):
        rows = [(0, b"one"), (3, b"two"), (0, b"one")]
        trial.check_replies(rows, rows)
        for replacement in [
            rows[:-1],
            [rows[1], rows[0], rows[2]],
            [*rows[:2], (0, b"drift")],
            [(False, b"one"), *rows[1:]],
            [(3, b"one"), *rows[1:]],
        ]:
            with self.assertRaisesRegex(ValueError, "oracle"):
                trial.check_replies(rows, replacement)

    def test_rotation_and_paired_totals(self):
        for column in zip(*trial.ROTATION, strict=True):
            self.assertEqual(set(column), {"baseline", "fast", "vera"})
        times = [trial.timing(10, 2, 1), trial.timing(1, 10, 1), trial.timing(3, 3, 1)]
        stats = trial.medians(times)
        self.assertEqual(stats["total_ns"], 12)
        self.assertEqual(stats["elapsed_ns"], 3)
        with self.assertRaises(ValueError):
            trial.medians(times[1:])
        with self.assertRaises(ValueError):
            trial.timing(1, -1, 1)

    def test_changed_tools_discard_entire_run(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            binary = root / "tool"
            binary.write_bytes(b"old")
            with (
                patch.object(
                    trial, "pins", side_effect=[{"compiler": "A"}, {"compiler": "B"}]
                ),
                patch.object(trial, "case", return_value={}),
                self.assertRaisesRegex(ValueError, "tool drift"),
            ):
                trial.run(binary, root, None, False)

    def test_counter_equivalence_and_graph_batch(self):
        baseline = dict(
            single=4,
            grouped=0,
            compiler_processes=6,
            compiler_hashes=6,
            proofs=2,
            solves=6,
            replays=1,
            comparisons=10,
            proof_hits=25,
            contract_hits=26,
        )
        fast = dict(
            baseline, compiler_hashes=0, acceleration=dict(hits=4, compared_bytes=1024)
        )
        for grouped in (False, True):
            if grouped:
                fast.update(single=1, grouped=1, compiler_processes=4)
            trial.check_work(baseline, fast, 3, grouped)
            for key in (
                "proofs",
                "solves",
                "comparisons",
                "replays",
                "single",
                "compiler_processes",
                "proof_hits",
                "contract_hits",
            ):
                bad = copy.deepcopy(fast)
                bad[key] -= 1
                with self.assertRaises(ValueError):
                    trial.check_work(baseline, bad, 3, grouped)
            for key in ("hits", "compared_bytes"):
                bad = copy.deepcopy(fast)
                bad["acceleration"][key] = 0
                with self.assertRaises(ValueError):
                    trial.check_work(baseline, bad, 3, grouped)

    def test_resident_must_replay_without_one_shot_work(self):
        for novel in (3, 6):
            baseline = dict(
                single=novel + 1,
                grouped=0,
                compiler_processes=novel + 3,
                compiler_hashes=novel + 3,
                proofs=2,
                solves=6,
                replays=1,
                comparisons=10,
                proof_hits=25,
                contract_hits=26,
            )
            cache = dict(
                hits=5,
                compared_bytes=9000,
                worker_graph=novel + 1,
                worker_interpret=1,
                worker_trace=1,
            )
            fast = dict(
                baseline,
                single=0,
                compiler_processes=0,
                compiler_hashes=0,
                acceleration=cache,
            )
            trial.check_work(baseline, fast, novel, False, True)
            for key in ("worker_graph", "worker_interpret", "worker_trace"):
                bad = copy.deepcopy(fast)
                bad["acceleration"][key] -= 1
                with self.assertRaisesRegex(ValueError, "resident"):
                    trial.check_work(baseline, bad, novel, False, True)
            with self.assertRaisesRegex(ValueError, "resident"):
                trial.check_work(
                    baseline, dict(fast, compiler_processes=1), novel, False, True
                )

    def test_resident_requires_library_and_excludes_grouping(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            binary = root / "driver"
            binary.write_bytes(b"test")
            with patch.object(trial, "case", side_effect=AssertionError):
                for grouped, library in (
                    (True, binary),
                    (False, None),
                    (False, Path("relative.rlib")),
                ):
                    with self.assertRaisesRegex(ValueError, "resident"):
                        trial.run(
                            binary, root, None, grouped, resident=True, library=library
                        )

    def test_library_pin_covers_exact_bytes(self):
        with tempfile.TemporaryDirectory() as d:
            library = Path(d) / "lib.rlib"
            library.write_bytes(b"library")
            with patch.object(
                trial.grouped, "pins", side_effect=lambda _: dict(drivers={})
            ):
                pinned = trial.pins(library, library, True)
                self.assertEqual(pinned["library"], trial.review.digest(b"library"))
                for extension in ("rs", "py"):
                    self.assertIn(
                        f"scripts/graph_review/preview_worker.{extension}",
                        pinned["drivers"],
                    )
                library.write_bytes(b"changed")
                self.assertNotEqual(pinned, trial.pins(library, library, True))

    def test_one_start_requires_resident(self):
        with self.assertRaisesRegex(ValueError, "resident"):
            trial.run(Path("/tool"), Path("/scratch"), None, one_start=True)

    def test_one_start_binds_only_worker_and_first_graph(self):
        ordinary = dict(
            single=1,
            grouped=0,
            compiler_processes=1,
            launches=1,
            worker_starts=0,
            baseline_graphs=1,
            proofs=9,
            solves=26,
            replays=0,
        )
        resident = dict(ordinary, single=0, compiler_processes=0, worker_starts=1)
        cache = dict(worker_graph=1, worker_interpret=0, worker_trace=0)
        trial.check_setup(ordinary, resident, cache, True, True)
        for key in (
            "worker_starts",
            "launches",
            "single",
            "compiler_processes",
            "baseline_graphs",
            "proofs",
            "solves",
            "replays",
        ):
            with self.assertRaisesRegex(ValueError, "setup"):
                trial.check_setup(
                    ordinary,
                    dict(resident, **{key: resident[key] + 1}),
                    cache,
                    True,
                    True,
                )
        for key in cache:
            with self.assertRaisesRegex(ValueError, "setup"):
                trial.check_setup(
                    ordinary, resident, dict(cache, **{key: cache[key] + 1}), True, True
                )
        trial.check_setup(
            ordinary,
            dict(ordinary, worker_starts=1, launches=2),
            dict(cache, worker_graph=0),
            True,
            False,
        )
