"""Mutation and replay controls for exact-base edit comparisons."""

import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "rename", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_histories_have_matching_candidate_forms(self):
        for language in ("semaprax", "ailang"):
            for count in (0, 32):
                sources, plan, cover = m.history(language, count)
                self.assertEqual(len(json.loads(plan)[1]), 3)
                self.assertEqual(len(json.loads(cover)[1]), 1)
                for request in (plan, cover):
                    frames = m.checked_frames(sources, request)
                    self.assertEqual(len(frames), 4)
                    self.assertEqual(json.loads(frames[3])[0], m.m.sha(sources[2]))
                    self.assertNotEqual(json.loads(frames[3])[0], m.m.sha(sources[1]))

    def test_stale_overlapping_duplicate_or_partial_rename(self):
        sources, request, _ = m.history("semaprax", 32)
        for mutate in (
            lambda p: p.__setitem__(0, m.m.sha(sources[1])),
            lambda p: p[1].insert(0, p[1][0]),
            lambda p: p[1][0].__setitem__(1, p[1][1][0] + 1),
            lambda p: p[1].pop(),
            lambda p: p[2][0].__setitem__(2, "false"),
            lambda p: p.pop(),
        ):
            plan = json.loads(request)
            mutate(plan)
            with self.assertRaises(ValueError):
                m.checked_frames(sources, m.m.wire(plan))

    def test_empty_and_changed_history(self):
        sources, plan, _ = m.history("ailang", 0)
        for changed in (
            [],
            sources[:-1],
            sources[::-1],
            [sources[0]] * 4,
            [*sources[:2], b"other", sources[-1]],
        ):
            with self.assertRaises(ValueError):
                m.checked_frames(changed, plan)

    def test_reply_identity_order_and_exit(self):
        replies = [b"a\n", b"b\n", b"c\n", b"b\n"]
        expected = b"".join(replies)
        m.compare((1, expected), replies)
        for status, data in (
            (0, expected),
            (1, expected[:-1]),
            (1, expected.replace(b"c", b"d")),
            (1, b"".join(replies[::-1])),
        ):
            with self.assertRaises(ValueError):
                m.compare((status, data), replies)

    def test_exact_prior_inputs_and_responses(self):
        states = [b"a", b"b", b"a", b"d"]

        def costs(seq):
            return [m.m.sha(v) for v in seq]

        old = {
            key: costs(states) for key in ["source_sha256", "full", "replies", "edit"]
        }
        m.require_prior(old, states, states, states, costs)
        for key in old:
            with self.assertRaises(ValueError):
                m.require_prior(
                    {**old, key: old[key][1:]}, states, states, states, costs
                )
