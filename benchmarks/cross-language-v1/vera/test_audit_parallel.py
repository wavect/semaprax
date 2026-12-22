"""Fresh reports must not inherit the older study's historical permissions."""

import unittest
import audit_parallel as study


class ParallelStudy(unittest.TestCase):
    def test_exact_capture(self):
        study.audit(study.captures())

    def test_cross_build_rejections(self):
        new = study.captures()
        old = study.previous.captures()
        with self.assertRaisesRegex(ValueError, "stale source pins"):
            study.cost.audit(old["session"], old["cli"])
        with self.assertRaisesRegex(ValueError, "wrong historical"):
            study.cost.audit(new["session"], new["cli"], archive_xiv=True)

    def test_reject_drift(self):
        for path, value, reason in (
            (("launch", "rows", 0, "order"), ["parallel", "serial"], "rotation"),
            (("launch", "rows", 3, "times_ns", "serial"), True, "startup duration"),
            (("launch", "summary", "parallel_first"), -1, "summary drift"),
            (("launch", "compiler"), "stale", "wrong timed worker"),
            (("build", "inputs", "semaprax"), "stale", "unexpected build"),
            (
                ("native", "cases", 0, "linked_transfer", "initial", "argument"),
                17,
                "main argument",
            ),
            (
                ("native", "cases", 5, "linked_transfer", "arena", "push_words", 83),
                0,
                "token publication",
            ),
            (
                ("native", "cases", 5, "linked_transfer", "exit", "guard_slot"),
                0,
                "wrong guard",
            ),
            (("native", "cases", 1, "native", "exit"), 73, "case drift"),
            (
                ("native", "tools", "validation", "Arena.lean"),
                "stale",
                "proof source drift",
            ),
        ):
            with self.subTest(path=path):
                data = study.captures()
                row = data
                for name in path[:-1]:
                    row = row[name]
                row[path[-1]] = value
                with self.assertRaisesRegex(ValueError, reason):
                    study.audit(data)
