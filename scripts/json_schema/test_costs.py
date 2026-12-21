"""Focused tests for setup-inclusive, whole-batch transfer accounting."""

import unittest

import costs


def example():
    def row(size, o, cl):
        return {"bytes": size, "o200k_base": o, "cl100k_base": cl}

    return dict(
        binding="sha256:" + "a" * 64,
        outputs="sha256:" + "b" * 64,
        cases=2,
        codes=[0, 10],
        schema=row(40, 20, 15),
        source=row(300, 112, 88),
        setup=row(100, 30, 11),
        compact=row(5, 4, 4),
        expanded=row(55, 24, 16),
    )


class Reuse(unittest.TestCase):
    def test_setup_once_and_strict_savings(self):
        metrics = example()
        actual = costs.compare(metrics)
        self.assertEqual(metrics, example())
        self.assertEqual(set(actual), {"bytes", "o200k_base", "cl100k_base"})
        self.assertEqual(
            actual["bytes"],
            {
                "generation": {"schema": 40, "source": 300, "total": 340},
                "firstCheaperBatch": 3,
                "batches": {
                    "1": {"compactWithSetup": 105, "expanded": 55},
                    "2": {"compactWithSetup": 110, "expanded": 110},
                    "10": {"compactWithSetup": 150, "expanded": 550},
                },
            },
        )
        self.assertEqual(actual["o200k_base"]["firstCheaperBatch"], 2)
        self.assertEqual(actual["cl100k_base"]["firstCheaperBatch"], 1)
        for unit, comparison in actual.items():
            first = comparison["firstCheaperBatch"]
            for n in (1, 2, 10):
                totals = comparison["batches"][str(n)]
                self.assertEqual(
                    totals["compactWithSetup"] < totals["expanded"], n >= first
                )

    def test_generation_is_separate(self):
        metrics = example()
        before = costs.compare(metrics)
        for name in ("schema", "source"):
            metrics[name] = {unit: cost * 2 for unit, cost in metrics[name].items()}
        after = costs.compare(metrics)
        for unit, result in after.items():
            generation = result.pop("generation")
            old = before[unit].pop("generation")
            self.assertEqual(generation, {k: 2 * v for k, v in old.items()})
            self.assertEqual(result, before[unit])

    def test_no_savings_or_large_break_even(self):
        metrics = example()
        metrics["expanded"] = {"bytes": 6, "o200k_base": 4, "cl100k_base": 3}
        metrics["setup"]["bytes"] = 2**60
        actual = costs.compare(metrics)
        self.assertIsNone(actual["o200k_base"]["firstCheaperBatch"])
        self.assertIsNone(actual["cl100k_base"]["firstCheaperBatch"])
        self.assertEqual(actual["bytes"]["firstCheaperBatch"], 2**60 + 1)

    def test_refuse_malformed_inputs(self):
        for changes in (
            dict(cases=0, codes=[]),
            dict(cases=True, codes=[0]),
            dict(cases=1),
            dict(codes=[False, 10]),
            dict(codes=[-1, 10]),
            dict(codes=[0, 1]),
            dict(codes="00"),
            dict(binding="sha256:abc"),
            dict(outputs="a" * 64),
            dict(source=None),
            dict(schema={}),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                costs.compare({**example(), **changes})

    def test_refuse_invalid_costs(self):
        for stream in costs.STREAMS:
            for field, value in (
                ("bytes", None),
                ("bytes", "5"),
                ("bytes", 0),
                ("cl100k_base", False),
                ("cl100k_base", 0.1),
                ("o200k_base", -2),
                ("o200k_base", 999),
                ("other", 1),
            ):
                metrics = example()
                metrics[stream][field] = value
                with (
                    self.subTest(stream=stream, field=field, value=value),
                    self.assertRaises(ValueError),
                ):
                    costs.compare(metrics)


if __name__ == "__main__":
    unittest.main()
