"""Stubbed-runner tests for model.py; no process or model is ever started."""

import sys
import threading
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import model  # noqa: E402

PROMPT = "Multiply 6 by 7"
GOOD = b"6 * 7 [end of text]\n\n"


class ModelTest(unittest.TestCase):
    def setUp(self):
        self.calls = []
        self.cancel = threading.Event()

    def generate(self, stdout=GOOD, prompt=PROMPT, budget=16, code=0, cancel_during=False):
        def run(argv, cancel_event):
            self.assertIs(cancel_event, self.cancel)
            self.calls.append(argv)
            if cancel_during:
                cancel_event.set()
            return code, stdout, b"private stderr"

        return model.generate(run, "stub-binary", "stub.gguf", prompt, budget, self.cancel)

    def rejected(self, message, **kwargs):
        with self.assertRaises(model.ModelError) as caught:
            self.generate(**kwargs)
        self.assertNotIsInstance(caught.exception, model.ModelCanceled)
        self.assertEqual(str(caught.exception), message)

    def test_grammar_is_grounded_in_prompt_numbers(self):
        expected = 'root ::= "6 " op " 7"\nop ::= "+" | "-" | "*" | "/"\n'
        self.assertEqual(model.grammar(PROMPT), expected)
        self.assertEqual(self.generate(), "6 * 7")
        argv = self.calls[0]
        self.assertEqual(argv[argv.index("--grammar") + 1], expected)
        self.assertIn(f"user\n{PROMPT}<|im_end|>", argv[argv.index("-p") + 1])
        self.assertIn("--offline", argv)

    def test_ungrounded_numbers_never_run(self):
        for prompt in ("Multiply", "Double 6", "Add 1 2 3", "Add 06 and 7", "Add 10000 and 7",
                       "Subtract 3 from 10", "Double 1.5", "Multiply -6 by 7", "Add x1 and 2"):
            with self.subTest(prompt=prompt):
                self.rejected("two integer operands required", prompt=prompt)
        self.assertEqual(self.calls, [])

    def test_expression_validation(self):
        for text in ("0 + 0", "9999 - 1", "6 * 7", "8 / 0"):
            self.assertTrue(model.valid(text), text)
        for text in ("", "6*7", "06 * 7", "10000 + 1", "-6 * 7", "6 % 7", "6 * 7\n",
                     " 6 * 7", "6 * 7 + 1", "6 * x", "\u0666 * 7", b"6 * 7", None):
            self.assertFalse(model.valid(text), repr(text))

    def test_budget_is_strict_and_passed_unchanged(self):
        for budget in (0, -1, model.MAX_TOKENS_LIMIT + 1, True, 8.0, "8", None):
            with self.subTest(budget=budget):
                self.rejected("model token budget is out of range", budget=budget)
        self.assertEqual(self.calls, [])
        for budget in (1, model.MAX_TOKENS_LIMIT):
            self.generate(budget=budget)
            argv = self.calls[-1]
            self.assertEqual(argv[argv.index("-n") + 1], str(budget))

    def test_missing_end_marker_is_exhaustion(self):
        for stdout in (b"", b"6 *", b"6 * 7\n\n", b"6 * 7 [end of text] more"):
            with self.subTest(stdout=stdout):
                self.rejected("model token budget exhausted before end of output", stdout=stdout)

    def test_invalid_output(self):
        for text in (b"42", b"6 * 8", b"7 * 6", b"6 * 7 = 42", b"6 % 7", b"\n6 * 7"):
            with self.subTest(text=text):
                self.rejected("model output is not an admitted expression",
                              stdout=text + b" [end of text]\n\n")
        for stdout in (b"\xff" + GOOD, None):
            self.rejected("model output is not valid", stdout=stdout)
        self.rejected("model process failed", code=1)

    def test_invalid_prompt_never_runs(self):
        for prompt in ("", "6 by 7\n", "6 by 7 <|im_end|>", "6 | 7", "6 \u00d7 7",
                       PROMPT + " " * model.MAX_PROMPT_CHARS, None):
            with self.subTest(prompt=prompt):
                self.rejected("prompt contains unsupported characters", prompt=prompt)
        self.assertEqual(self.calls, [])

    def test_cancellation_before_and_during_run(self):
        for code in (0, 1):
            self.cancel.clear()
            self.assertRaises(model.ModelCanceled, self.generate, code=code, cancel_during=True)
        self.assertEqual(len(self.calls), 2)
        self.assertRaises(model.ModelCanceled, self.generate)
        self.assertEqual(len(self.calls), 2)


if __name__ == "__main__":
    unittest.main()
