"""Audit theorem inventory handling without invoking any toolchain."""

from pathlib import Path
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import joint_replay as joint  # noqa: E402


class JointTests(unittest.TestCase):
    def test_inventory(self):
        text = joint.native.strict_json((HERE / "joint.json").read_bytes())["lean"][
            "axioms"
        ]
        joint.inventory(text, 5)
        prefix, section = text.split("'Joint.Case0.agreement'", 1)
        for changed in (
            prefix,
            text.replace("Joint.Case1.agreement", "Joint.Case2.agreement"),
            text.replace(
                "SelectorRoundTrip.parse_encode", "SelectorRoundTrip.unchecked"
            ),
            prefix
            + "'Joint.Case0.agreement'"
            + section.replace("propext", "sorryAx", 1),
            prefix
            + "'Joint.Case0.agreement'"
            + section.replace(
                "propext", "GraphProof.case4._native.bv_decide.ax_1_40", 1
            ),
            text + "unexpected warning",
        ):
            with self.assertRaises(ValueError):
                joint.inventory(changed, 5)

    def test_joint_proof_uses_bytes_and_same_graph(self):
        data = joint.joint(2, b"example", b"wasm", [123, 456], b"other")
        self.assertIn("Sequence.returned Sequence.archCond", data)
        self.assertIn("GraphProof.case2 x y", data)
        self.assertIn("SelectorSource.bound source file GraphProof.ast2", data)
        self.assertIn("List Nat := [123, 456]", data)
        self.assertIn("source : List Nat := " + str(list(b"example")), data)
        self.assertIn("file : List Nat := " + str(list(b"wasm")), data)
        self.assertIn("source " + str(list(b"other")), data)


if __name__ == "__main__":
    unittest.main()
