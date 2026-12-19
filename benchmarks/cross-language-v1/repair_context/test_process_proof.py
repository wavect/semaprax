import unittest

from common import CheckedFailure
from exprc_pair import CASES
from process_proof import audit, obligations, plan_tree


class ProcessProof(unittest.TestCase):
    def test_exact_inventory(self):
        line = "'Portable.certified' depends on axioms: [propext, Classical.choice, Quot.sound]\n"
        self.assertIn("Portable.certified", audit(line, ["Portable.certified"]))
        for text in (
            "",
            line * 2,
            line.replace("certified", "other"),
            line + "warning: unchecked\n",
            *(line.replace("propext", x) for x in ("sorryAx", "Lean.ofReduceBool", "Extra.fact")),
        ):
            with self.subTest(text=text), self.assertRaises(CheckedFailure):
                audit(text, ["Portable.certified"])

    def test_obligations_use_observed_plan_image_and_signed_line(self):
        _, data, value = CASES[2]
        text = obligations(2, data, value, b"7p2r-", b"\x7fELF")
        self.assertIn("Tree.sub (Tree.const ⟨2, by decide⟩) (Tree.const ⟨7, by decide⟩)", text)
        self.assertIn("[55, 112, 50, 114, 45]", text)
        self.assertIn("[127, 69, 76, 70]", text)
        self.assertIn('PrintsWhenRun (.ofList image2) "-5\\n"', text)
        self.assertNotIn("native_decide", text)
        self.assertNotIn("sorry", text)
        with self.assertRaises(CheckedFailure):
            plan_tree(data, 5)
