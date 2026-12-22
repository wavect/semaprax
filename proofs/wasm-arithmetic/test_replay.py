"""Evidence admission, graph identity and stale-input tests."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay as r  # noqa: E402


class Evidence(unittest.TestCase):
    def test_inventory(self):
        names = [
            "CheckedArith." + n
            for n in (
                "binary_agrees",
                "unary_agrees",
                "binary_range",
                "unary_range",
                "eval_ok",
                "eval_fault",
                "eval_error",
            )
        ]
        names += [
            "CheckedMachine.simulate",
            "CheckedModule.correct",
            "ArithmeticCase0.exported",
        ]
        valid = "\n".join(
            f"'{n}' depends on axioms: [propext, Quot.sound]" for n in names
        )
        self.assertEqual(list(r.check_inventory(valid, 1)), names)
        for bad in (
            valid.replace("propext", "sorryAx"),
            valid.replace("propext", "Lean.ofReduceBool"),
            valid.replace("Case0", "Case1"),
            valid + "\n" + valid,
            valid.rpartition("\n")[0],
        ):
            with self.assertRaises(ValueError):
                r.check_inventory(bad, 1)

    def test_reject_duplicate_graph_fields(self):
        with self.assertRaises(ValueError):
            json.loads('{"op":"-","op":"+"}', object_pairs_hook=r.unique)


@unittest.skipUnless(
    os.getenv("SPX") and os.getenv("LEAN") and os.getenv("NODE"),
    "set SPX, LEAN and NODE",
)
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.path = self.root / "source.spx"
        self.path.write_text(r.TEMPLATE.replace("EXPR", "x - y"))
        self.tool = Path(os.environ["SPX"])

    def test_graph_reification(self):
        data = json.loads(r.command(self.root, self.tool, "graph", self.path))
        self.assertEqual(r.reify(data), (("sub", "x", "y"), [4, 9]))
        for mutation in (
            "duplicate",
            "projection",
            "contract",
            "entry",
            "operator",
            "effect",
        ):
            doc = copy.deepcopy(data)
            nodes = {f["id"]: f for f in doc["nodes"]}
            fn = nodes["app.select"]
            body = fn["body"]["tail"]
            if mutation == "duplicate":
                body["right"]["id"] = body["left"]["id"]
            elif mutation == "projection":
                body["left"]["place"]["projections"] = ["invalid"]
            elif mutation == "contract":
                fn["ensures_graph"] = [True]
            elif mutation == "entry":
                nodes["app.main"]["body"]["tail"]["args"][0]["value"] = "64"
            elif mutation == "operator":
                body["op"] = "--"
            else:
                fn["effects"] = ["io"]
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                r.reify(doc)

    def test_wrong_artifact_and_stale_receipt_release_nothing(self):
        cmd = [
            sys.executable,
            "-I",
            "-B",
            r.__file__,
            "--compiler",
            self.tool,
            "--node",
            os.environ["NODE"],
            "--lean",
            os.environ["LEAN"],
            "--scratch",
            self.root,
            "--source",
            self.path,
        ]
        bad = self.root / "invalid"
        bad.write_bytes(b"{}")
        for flag, reason in (
            ("--artifact", b"differs from build"),
            ("--verify", b"stale receipt"),
        ):
            proc = subprocess.run([*cmd, flag, bad], capture_output=True, timeout=160)
            self.assertEqual(proc.returncode, 2, proc.stderr)
            self.assertIn(reason, proc.stderr)
            self.assertFalse(proc.stdout)


if __name__ == "__main__":
    unittest.main()
