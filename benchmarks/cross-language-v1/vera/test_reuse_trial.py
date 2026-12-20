"""Control cases for the fixed-specification graph reuse measurement."""

import unittest
import reuse_trial as trial


class WorkControls(unittest.TestCase):
    def test_identical_repeated_source_and_weaker_contract(self):
        sources = {key: trial.fixed.fixtures(key)[1] for key in trial.fixed.CASES}
        self.assertEqual(len(set(sources.values())), 4)
        self.assertEqual(sources["different"], sources["repeat"])
        self.assertIn(b"ensures true", sources["weaken"])
        self.assertIn(b"ensures result >= 0", sources["different"])

    def test_count_independent_graph_work_and_runtime_replays(self):
        counts = {
            "ordinary": dict(
                compiler_hashes=14, compiler_processes=10, proofs=5, single=8, grouped=0
            ),
            "reused": dict(
                compiler_hashes=10, compiler_processes=6, proofs=5, single=4, grouped=0
            ),
            "grouped": dict(
                compiler_hashes=8, compiler_processes=4, proofs=5, single=1, grouped=1
            ),
        }
        trial.check_work(counts)
        for mode, work in counts.items():
            for counter in work:
                with self.assertRaises(ValueError):
                    trial.check_work(
                        {**counts, mode: {**work, counter: work[counter] + 1}}
                    )
