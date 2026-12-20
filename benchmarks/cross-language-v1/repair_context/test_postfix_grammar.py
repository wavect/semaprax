import unittest

from common import CheckedFailure, Completed
from postfix_grammar import CORPUS_COUNT, CORPUS_SHA256, corpus, corpus_digest, verify
from postfix_oracle import HEADER


class GrammarTests(unittest.TestCase):
    def test_inventory(self):
        words = corpus()
        self.assertEqual(len(words), CORPUS_COUNT)
        self.assertEqual(corpus_digest(words), CORPUS_SHA256)
        self.assertEqual(len(set(words)), len(words))
        self.assertLessEqual(len(words), 2400)

    def test_controls(self):
        source = b"72-"
        correct = HEADER + b"    let v0 = 7;\n    let v1 = 2;\n    let v2 = v0 - v1;\n    v2\n}\n"
        self.assertTrue(verify(source, Completed(0, correct, b"")))
        self.assertFalse(verify(b"+", Completed(2, b"", b"invalid expression\n")))
        for source, output in [
            (source, Completed(0, correct.replace(b"v0 - v1", b"v1 - v0"), b"")),
            (source, Completed(1, b"", b"")),
            (b"+", Completed(1, b"", b"invalid expression\n")),
            (b"+", Completed(2, b"partial", b"invalid expression\n")),
            (b"+", Completed(2, b"", b"wrong\n")),
        ]:
            with self.subTest(source=source, output=output), self.assertRaises(CheckedFailure):
                verify(source, output)


if __name__ == "__main__":
    unittest.main()
