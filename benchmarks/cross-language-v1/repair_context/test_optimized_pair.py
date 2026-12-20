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


class Timing(unittest.TestCase):
    def test_receipt_refuses_drift(self):
        from copy import deepcopy
        from common import strict_json
        from launch_pairs import HERE, validate_observations

        history = strict_json(
            (HERE / "launch-observations.json").read_bytes(), "launches"
        )
        record = strict_json(
            (HERE / "source-observations.json").read_bytes(), "source replay"
        )
        self.assertEqual(validate_observations(history, record)["pairs"], 363)
        for key in ("even_order", "odd_order", "clock", "comparison"):
            with self.subTest(key=key), self.assertRaises(CheckedFailure):
                validate_observations({**history, key: ""}, record)
        altered = deepcopy(history)
        altered["summary"]["wins"] += 1
        with self.assertRaises(CheckedFailure):
            validate_observations(altered, record)
        altered = deepcopy(record)
        del altered["sources"]["SourceCompiler.lean"]
        with self.assertRaises(CheckedFailure):
            validate_observations(history, altered)

    def test_order_and_statistics(self):
        from launch_pairs import summarize

        cases = [("a", b"1", 1), ("b", b"2", 2)]
        rows = [
            ["a", 9, 3, 3, 9, 3, 9, 9, 3],
            ["b", 3, 9, 9, 3, 9, 3, 3, 9],
        ]
        result = summarize(cases, rows)
        self.assertEqual(result["wins"], 2)
        self.assertEqual(result["median_delta_ns"], -6)
        for malformed in [
            rows[::-1],
            rows[:1],
            [rows[0], rows[1][:-1]],
            [rows[0], ["b", *[0] * 8]],
        ]:
            with self.assertRaises(CheckedFailure):
                summarize(cases, malformed)


if __name__ == "__main__":
    unittest.main()
