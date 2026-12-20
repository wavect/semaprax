import unittest
from common import CheckedFailure
from x86_kernel import check_axioms, expression, literal, negative_cases, source_for_case


class KernelGenerator(unittest.TestCase):
    def test_expression_order(self):
        tree, result = expression(b"7 2 - 3 * ~")
        self.assertEqual(result, -15)
        self.assertIn(
            "(Postfix.Expr.sub (Postfix.Expr.digit ⟨7, by decide⟩) (Postfix.Expr.digit ⟨2, by decide⟩))",
            tree,
        )
        self.assertIn("Postfix.Expr.neg", tree)

    def test_reject_invalid(self):
        for source in (b"", b"1 +", b"1 2", b"a"):
            with self.assertRaises(CheckedFailure):
                expression(source)
        with self.assertRaises(CheckedFailure):
            literal(b"0" * 4097)
        with self.assertRaises(CheckedFailure):
            negative_cases([(b"1", b"no image")])

    def test_axioms(self):
        check_axioms(
            b"'image0' does not depend on any axioms\n'execution0' depends on axioms: [propext, Quot.sound]\n",
            ["image0", "execution0"],
        )
        for line in (
            b"'x' depends on axioms: [sorryAx]\n",
            b"'x' depends on axioms: [Unknown.ax]\n",
            b"garbage",
        ):
            with self.assertRaises(CheckedFailure):
                check_axioms(line, ["x"])

    def test_generated_cases(self):
        text = source_for_case(1, b"1 2 -", b"abc")
        self.assertIn("PostfixLinux.compiled expression1 (by decide)", text)
        self.assertIn("[255, 255, 255, 255, 255, 255, 255, 255]", text)
        self.assertIn("[97, 98, 99] = PostfixLinux.link", text)


if __name__ == "__main__":
    unittest.main()
