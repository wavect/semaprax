import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import break_body


def node(ty="i64", params=None, name="choose"):
    return {"name": name, "return_type_id": ty, "params": params or []}


def param(name, ty):
    return {"name": name, "type_id": ty, "ownership_mode": "value"}


class BreakBodyTests(unittest.TestCase):
    def test_atom_replacements_are_bounded_and_preserve_other_bytes(self):
        source = (
            b'module demo;\n\n@id("choose")\nfn choose(x: i64) -> i64\n{\n    x\n}\n'
        )
        generated = break_body.candidates(source, node(params=[param("x", "i64")]))
        self.assertEqual([x[0] for x in generated], ["0", "1", "-1"])
        for replacement, candidate in generated:
            self.assertEqual(
                candidate.replace(b"    " + replacement.encode() + b"\n", b"    x\n"),
                source,
            )
        constant = source.replace(b"    x\n", b"    42\n")
        self.assertEqual(
            [
                x[0]
                for x in break_body.candidates(
                    constant, node(params=[param("x", "i64")])
                )
            ],
            ["0", "1", "-1", "x"],
        )
        with self.assertRaises(ValueError):
            break_body.candidates(
                source.replace(b"    x\n", b"    x + 1\n"),
                node(params=[param("x", "i64")]),
            )

    def test_typed_literals(self):
        for ty, expected in (("i32", ["1i32", "-1i32", "x"]), ("u8", ["1u8", "x"])):
            source = f"fn choose(x: {ty}) -> {ty}\n{{\n    0{ty}\n}}\n".encode()
            rows = break_body.candidates(source, node(ty, [param("x", ty)]))
            self.assertEqual([name for name, _ in rows], expected)

    def test_cases_and_failure_classification(self):
        info = node(params=[param("x", "i64"), param("flag", "bool")])
        self.assertEqual(
            break_body.cases_from_bytes(b'[["0","true"],["-1","false"]]', info),
            [["0", "true"], ["-1", "false"]],
        )
        for data in (
            b"[]",
            b'[[0,"true"]]',
            b'[["-0","true"]]',
            b'[["1","yes"]]',
            b'[["1"]]',
        ):
            with self.subTest(data=data), self.assertRaises(ValueError):
                break_body.cases_from_bytes(data, info)
        before = {"kind": "returned", "type": "i64", "value": "1"}
        after = {"kind": "returned", "type": "i64", "value": "2"}
        self.assertEqual(break_body.classify(before, after), "changed_return")
        self.assertEqual(break_body.classify(before, before), "same_sampled_behavior")
        self.assertEqual(
            break_body.classify(before, break_body.regression.POST),
            "postcondition_failure",
        )
        self.assertEqual(
            break_body.classify(before, {"kind": "fuel_exhausted"}), "other_failure"
        )
        self.assertEqual(
            break_body.classify({"kind": "fuel_exhausted"}, after),
            "baseline_not_returned",
        )


@unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
class LiveTests(unittest.TestCase):
    def test_generation_and_exact_replay(self):
        source = (
            b'module demo;\n\n@id("demo.identity")\nfn identity(x: i64) -> i64\n{\n    x\n}\n\n'
            b'@id("app.main")\nfn main() -> i64\n{\n    0\n}\n'
        )
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as root:
            root = Path(root)
            baseline = root / "source.spx"
            baseline.write_bytes(source)
            cases = root / "cases.json"
            cases.write_text('[["0"],["2"]]')
            command = [
                sys.executable,
                "-I",
                "-B",
                str(Path(__file__).with_name("break_body.py")),
                "--compiler",
                os.environ["SPX"],
                "--source",
                str(baseline),
                "--target",
                "demo.identity",
                "--cases",
                str(cases),
                "--scratch",
                str(root),
            ]
            result = subprocess.run(command, capture_output=True, timeout=600)
            self.assertEqual(result.returncode, 0, result.stderr)
            doc = json.loads(result.stdout)
            self.assertEqual(doc["authority"], "none")
            sampled = [m for m in doc["mutants"] if m["status"] == "sampled"]
            self.assertTrue(sampled)
            states = [
                case["classification"] for mutant in sampled for case in mutant["cases"]
            ]
            self.assertIn("changed_return", states)
            self.assertIn("same_sampled_behavior", states)
            receipt = root / "receipt.json"
            receipt.write_bytes(result.stdout)
            replay = subprocess.run(
                command + ["--verify", str(receipt)], capture_output=True, timeout=600
            )
            self.assertEqual(
                (replay.returncode, replay.stdout), (0, result.stdout), replay.stderr
            )
            receipt.write_bytes(b"{}\n")
            stale = subprocess.run(
                command + ["--verify", str(receipt)], capture_output=True, timeout=600
            )
            self.assertEqual((stale.returncode, stale.stdout), (1, b""))
            self.assertEqual(baseline.read_bytes(), source)


if __name__ == "__main__":
    unittest.main()
