"""Offline checks for the optimized editor comparison."""

from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import first_review as f  # noqa: E402


class FirstReview(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (f.HERE / "first_review.json").read_bytes()
        if (
            f.history.digest(raw)
            != "sha256:11b57d36c14befff255813d77694cbdcc4025f94b122cdef7292d3e4f583d530"
        ):
            raise ValueError("first review receipt changed")
        cls.data = json.loads(raw)
        cls.cli = cls.data["build"]["binaries"]["cli"]

    def test_build_and_observations(self):
        data = self.data
        self.assertEqual(data["schema"], "semaprax.intent-first-review.v1")
        self.assertEqual(data["development"], f.history.BURST_PIN)
        self.assertEqual(data["driver"], f.digest(Path(f.__file__)))
        f.validate(data["samples"], data["build"])
        self.assertEqual(data["optimized"], f.history.digest(f.reconstructed(self.cli)))
        self.assertRegex(data["review"], r"^sha256:[0-9a-f]{64}$")
        self.assertEqual(len(data["phases_ns"]), 3)
        for row in data["phases_ns"]:
            self.assertEqual(set(row), {"optimized", "development"})
            for times in row.values():
                self.assertEqual(len(times), 3)
                self.assertTrue(all(type(n) is int and n > 0 for n in times))

    def test_response_cost_and_nested_replay_drift(self):
        raw = f.reconstructed(self.cli)
        self.assertEqual(f.compare(raw, self.cli), self.data["optimized"])
        for path in [
            ("sessions", "deltaPull", "burst", "frames", 0),
            ("sessions", "intent", "burst", "sent", 0, "o200k_base"),
            ("tools", "binaries", "intentc"),
            ("matches", "lint"),
            ("history", "scale_digest"),
            ("replay",),
        ]:
            item = json.loads(raw)
            target = item
            for key in path[:-1]:
                target = target[key]
            target[path[-1]] = None
            with (
                self.subTest(path=path),
                self.assertRaisesRegex(ValueError, "archive drift"),
            ):
                f.compare(f.encode(item), self.cli)

    def test_refuse_wrong_build_or_unmeasured_rounds(self):
        with self.assertRaisesRegex(ValueError, "same CLI"):
            f.reconstructed(f.history.burst_archive()["history"]["tools"]["compiler"])
        for key in ("builder", "lock", "cli"):
            build = deepcopy(self.data["build"])
            build["inputs"][key] = "sha256:" + "0" * 64
            with self.assertRaisesRegex(ValueError, "input drift"):
                f.validate(self.data["samples"], build)
        for n in (False, 0, -1, 1.5):
            samples = deepcopy(self.data["samples"])
            samples["rounds"][0]["intent"]["burst"] = n
            with self.assertRaisesRegex(ValueError, "time"):
                f.validate(samples, self.data["build"])
