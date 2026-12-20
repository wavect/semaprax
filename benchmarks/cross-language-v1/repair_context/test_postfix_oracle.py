import unittest

from postfix_oracle import HEADER, Refusal, evaluate, validate


class PostfixOracleTests(unittest.TestCase):
    def test_exact_structure_and_order(self):
        source = b" 5\t2 -\r\n~ 3 * "
        generated = (
            HEADER + b"    let v0 = 5;\n    let v1 = 2;\n"
            b"    let v2 = v0 - v1;\n    let v3 = 0 - v2;\n"
            b"    let v4 = 3;\n    let v5 = v3 * v4;\n    v5\n}\n"
        )
        rows = validate(source, generated)
        self.assertEqual([r["offset"] for r in rows], [1, 3, 5, 8, 10, 12])
        self.assertEqual(rows[-1]["value"], -9)
        self.assertEqual(rows[2]["inputs"], [0, 1])
        for changed, index in [
            (generated.replace(b"v0 - v1", b"v1 - v0"), 2),
            (generated.replace(b"v5\n}", b"v4\n}"), 5),
            (generated + b" ", 5),
        ]:
            with self.assertRaises(Refusal) as failure:
                validate(source, changed)
            self.assertEqual(failure.exception.ordinal, index)
        with self.assertRaises(Refusal) as failure:
            validate(source, b"broken")
        self.assertIsNone(failure.exception.ordinal)

    def test_equal_results_do_not_excuse_swapped_dependencies(self):
        generated = HEADER + b"    let v0 = 5;\n    let v1 = 5;\n    let v2 = v0 - v1;\n    v2\n}\n"
        self.assertEqual(validate(b"55-", generated)[-1]["value"], 0)
        with self.assertRaises(Refusal) as failure:
            validate(b"55-", generated.replace(b"v0 - v1", b"v1 - v0"))
        self.assertEqual(failure.exception.ordinal, 2)

    def test_bounds_and_invalid_sources(self):
        cases = [
            (b"", None),
            (b" " * 129, None),
            (b"1 +", 1),
            (b"1 ~ ~ +", 3),
            (b"1 2", 1),
            (b"123456789", 8),
            (b"1\xff", 1),
            (b"1" + b"~" * 31, 31),
        ]
        for source, ordinal in cases:
            with self.subTest(source=source), self.assertRaises(Refusal) as failure:
                evaluate(source)
            self.assertEqual(failure.exception.ordinal, ordinal)
        self.assertEqual(evaluate(b"1" + b"~" * 30)[-1]["value"], 1)
        self.assertEqual(evaluate(b"12345678+++++++")[-1]["value"], 36)


if __name__ == "__main__":
    unittest.main()
