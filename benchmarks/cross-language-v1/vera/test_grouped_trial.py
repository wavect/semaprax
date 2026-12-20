"""Offline instrumentation and workload controls."""

import unittest
import grouped_trial as grouped


class GroupControls(unittest.TestCase):
    def test_workloads_are_aligned(self):
        for name, unique in [("distinct", 7), ("repeated", 4)]:
            spx, vera = [
                grouped.prior.sources(lang, name) for lang in ("semaprax", "vera")
            ]
            self.assertEqual(list(spx), list(vera))
            for values in (spx, vera):
                self.assertEqual(len(values), 7)
                self.assertEqual(len(set(values.values())), unique)

    def test_replay_and_hashes_are_counted(self):
        for novel in (3, 6):
            ordinary = dict(
                compiler_processes=novel + 3,
                compiler_hashes=novel + 3,
                single=novel + 1,
                grouped=0,
                proofs=2,
            )
            grouped_run = dict(
                compiler_processes=4, compiler_hashes=4, single=1, grouped=1, proofs=2
            )
            grouped.check_work(dict(ordinary=ordinary, grouped=grouped_run), novel)
            for key in grouped_run:
                bad = dict(grouped_run)
                bad[key] -= 1
                with self.assertRaises(ValueError):
                    grouped.check_work(dict(ordinary=ordinary, grouped=bad), novel)
