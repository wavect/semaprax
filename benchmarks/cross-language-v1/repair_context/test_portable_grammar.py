import unittest
from common import CheckedFailure
from portable_grammar import expected_plan


class PortableGrammar(unittest.TestCase):
    def test_right_first_and_operand_order(self):
        self.assertEqual(expected_plan("1 2 + 7 * ~"), b"7p2p1r+r*~\n")
        self.assertEqual(expected_plan("8 3 -"), b"3p8r-\n")
        self.assertEqual(expected_plan("1 2 3 - -"), b"3p2r-p1r-\n")
        self.assertEqual(expected_plan("0 ~ ~"), b"0~~\n")

    def test_envelope(self):
        for source in ("", "1 2", "+", "1 a", "é", "1 " * 9, "1 " * 32):
            with self.subTest(source=source), self.assertRaises(CheckedFailure):
                expected_plan(source)
        self.assertEqual(expected_plan("\t1\r\n"), b"1\n")


if __name__ == "__main__":
    unittest.main()
