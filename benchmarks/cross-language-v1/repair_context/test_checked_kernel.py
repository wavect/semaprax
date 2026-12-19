import unittest
from common import CheckedFailure
from checked_kernel import negative_cases, source_for_case


class CheckedKernel(unittest.TestCase):
    def test_case(self):
        text = source_for_case(1, b"1 2 -", b"abc")
        for name in ("image1", "capacity1", "bounded1", "execution1", "result1", "failure1"):
            self.assertIn(f"#print axioms {name}", text)
        self.assertIn("PostfixChecked.exact_result", text)
        self.assertIn("[255, 255, 255, 255, 255, 255, 255, 255]", text)

    def test_negative_fixtures(self):
        image = b"x" * 120 + b"\x59\x58\x48\x83\xf8\x08\x40\x0f\x95\xc7"
        self.assertEqual(len(negative_cases([(b"1 2 -", image)])), 3)
        with self.assertRaises(CheckedFailure):
            negative_cases([(b"1", b"invalid")])


if __name__ == "__main__":
    unittest.main()
