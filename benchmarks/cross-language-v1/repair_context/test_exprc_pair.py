import unittest
from pathlib import Path

from common import CheckedFailure
from exprc_pair import CASES, measure, notation, layouts
from postfix_oracle import Refusal


class Pair(unittest.TestCase):
    def test_fixed_mapping(self):
        self.assertEqual(len(CASES), 9)
        expected = [
            b"1 2 add 7 mul neg\n",
            b"7 2 sub\n",
            b"2 7 sub\n",
            b"5 6 sub 9 2 sub mul\n",
            b"0\n",
        ]
        for case, want in zip(CASES, expected):
            self.assertEqual(notation(case[1], case[2]), want)
        result = measure()
        self.assertEqual(len(result["cases"]), 9)
        self.assertTrue(all(case["execution"] is None for case in result["cases"]))

    def test_controlled_layouts(self):
        self.assertEqual(layouts(b"2\t7\r\n-"), (b"2 7 -\n", b"27-"))
        for _, source, value in CASES:
            spaced, compact = layouts(source)
            self.assertEqual(notation(spaced, value), notation(compact, value))
            self.assertEqual(notation(source, value), notation(compact, value))

    def test_invalid_and_wrong_value(self):
        with self.assertRaises(Refusal):
            notation(b"1+", 1)
        with self.assertRaises(CheckedFailure):
            notation(b"72-", -5)
        with self.assertRaises(CheckedFailure):
            measure(Path("relative"))


if __name__ == "__main__":
    unittest.main()
