import unittest

from common import CheckedFailure, Completed
from postfix_oracle import Refusal
from x86_grammar import encode, verify


class EncodingTests(unittest.TestCase):
    def test_exact_encodings(self):
        self.assertEqual(encode(b"72-"), bytes.fromhex("6a076a0259584829c850"))
        self.assertEqual(
            encode(b"12+~3*"), bytes.fromhex("6a016a0259584801c8505848f7d8506a035958480fafc150")
        )
        self.assertEqual(encode(b"0"), bytes.fromhex("6a00"))
        with self.assertRaises(Refusal):
            encode(b"7-")

    def test_strict_refusal_and_framing(self):
        self.assertTrue(verify(b"0", Completed(0, b"6a00\n", b"")))
        self.assertFalse(verify(b"7-", Completed(2, b"", b"invalid expression\n")))
        for source, output in [
            (b"0", Completed(0, b"6A00\n", b"")),
            (b"0", Completed(0, b"6a00", b"")),
            (b"0", Completed(0, b"6a01\n", b"")),
            (b"7-", Completed(1, b"", b"invalid expression\n")),
            (b"7-", Completed(2, b"00", b"invalid expression\n")),
        ]:
            with self.subTest(source=source, output=output), self.assertRaises(CheckedFailure):
                verify(source, output)


if __name__ == "__main__":
    unittest.main()
