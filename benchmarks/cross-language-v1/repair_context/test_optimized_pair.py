import unittest
from common import CheckedFailure
from optimized_pair import make_group, model_counts, update


class Metrics(unittest.TestCase):
    def test_scoring(self):
        group = make_group()
        for baseline, folded in ((100, 50), (100, 110), (100, 100)):
            update(group["image_bytes"], baseline, folded)
        self.assertEqual(
            group["image_bytes"],
            {"direct": 300, "folded": 260, "wins": 1, "losses": 1, "ties": 1},
        )

    def test_model_binding(self):
        from common import sha256

        image, expected, runner = b"elf", b"1\n", "runner"
        report = {
            "schema": "semaprax.model-guest.v1",
            "image": sha256(image),
            "runner": runner,
            "stdout": sha256(expected),
            "runs": [
                {"seed": 1, "steps": 5, "status": 0},
                {"seed": 17, "steps": 6, "status": 0},
            ],
        }
        self.assertEqual(model_counts(report, image, runner, expected), {1: 5, 17: 6})
        report["runs"][1]["seed"] = 1
        with self.assertRaises(CheckedFailure):
            model_counts(report, image, runner, expected)


if __name__ == "__main__":
    unittest.main()
